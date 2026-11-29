use std::f32::consts::TAU;

use super::{Camera, Geometry, Material, QuadLight, Scene, Surface, Triangle, Vec3, add_quad};

#[derive(Clone, Copy, Debug)]
pub enum StudioLight {
    Left,
    Right,
}

/// A fixed-camera product study with mirrored softbox positions.
pub fn studio_dial(aspect: f32, lighting: StudioLight) -> Result<(Scene, Camera), &'static str> {
    let materials = [
        Vec3::new(0.32, 0.34, 0.38),    // sweep
        Vec3::new(0.047, 0.070, 0.095), // graphite housing
        Vec3::new(0.051, 0.26, 0.30),   // coloured trim
        Vec3::new(0.16, 0.21, 0.25),    // matte knob
        Vec3::new(0.85, 0.82, 0.67),    // position mark
    ]
    .map(|albedo| Material::Diffuse { albedo });
    let mut surfaces = Vec::new();
    add_quad(
        &mut surfaces,
        [
            Vec3::new(-16.0, 0.0, -16.0),
            Vec3::new(-16.0, 0.0, 16.0),
            Vec3::new(16.0, 0.0, 16.0),
            Vec3::new(16.0, 0.0, -16.0),
        ],
        0,
    )?;

    // Each point gives the radius, height and material of the strip above it.
    let profile = [
        (0.62, 0.00, 1),
        (0.69, 0.035, 1),
        (0.70, 0.115, 1),
        (0.68, 0.145, 2),
        (0.62, 0.17, 2),
        (0.49, 0.17, 2),
        (0.47, 0.195, 3),
        (0.47, 0.30, 3),
        (0.44, 0.34, 3),
    ];
    let segments = 96;
    let directions: Vec<_> = (0..segments)
        .map(|index| {
            let (sin, cos) = (index as f32 * TAU / segments as f32).sin_cos();
            Vec3::new(cos, 0.0, sin)
        })
        .collect();
    let point = |index, radius, height| directions[index] * radius + Vec3::new(0.0, height, 0.0);
    let (top_radius, top_height, top_material) = profile[profile.len() - 1];
    for index in 0..segments {
        let next = (index + 1) % segments;
        for strip in profile.windows(2) {
            let [(radius, height, material), (upper_radius, upper_height, _)] =
                [strip[0], strip[1]];
            add_quad(
                &mut surfaces,
                [
                    point(index, radius, height),
                    point(index, upper_radius, upper_height),
                    point(next, upper_radius, upper_height),
                    point(next, radius, height),
                ],
                material,
            )?;
        }
        surfaces.push(Surface {
            geometry: Geometry::Triangle(Triangle::new(
                Vec3::new(0.0, top_height, 0.0),
                point(next, top_radius, top_height),
                point(index, top_radius, top_height),
            )?),
            material: top_material,
        });
    }

    add_quad(
        &mut surfaces,
        [
            Vec3::new(-0.014, 0.341, 0.30),
            Vec3::new(-0.014, 0.341, 0.39),
            Vec3::new(0.014, 0.341, 0.39),
            Vec3::new(0.014, 0.341, 0.30),
        ],
        4,
    )?;
    let side = match lighting {
        StudioLight::Left => -1.15,
        StudioLight::Right => 1.15,
    };
    let light = QuadLight::new(
        Vec3::new(side - 0.45, 1.75, 0.50),
        Vec3::new(0.90, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 0.76),
        Vec3::splat(12.0),
    )?;
    Ok((
        Scene::new(
            materials.to_vec(),
            surfaces,
            Some(light),
            Vec3::splat(0.065),
        )?,
        Camera::look_at(
            Vec3::new(0.0, 1.54, 2.9),
            Vec3::new(0.0, 0.10, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            31.0,
            aspect,
        )?,
    ))
}
