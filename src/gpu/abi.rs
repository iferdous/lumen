use bytemuck::{Pod, Zeroable};

use crate::bvh::FlatBvh;
use crate::camera::Camera;
use crate::integrator::Technique;
use crate::math::Vec3;
use crate::render_settings::{RenderSettings, View};
use crate::scene::{Environment, Geometry, Material, Scene};

use super::GpuResult;

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(super) struct Params {
    origin: [f32; 4],
    forward: [f32; 4],
    horizontal: [f32; 4],
    vertical: [f32; 4],
    extent: [u32; 2],
    target_spp: u32,
    dispatch_spp: u32,
    seed: u32,
    bounce_cap: u32,
    technique: u32,
    view: u32,
    counts: [u32; 4],
    flags: [u32; 4],
    horizon: [f32; 4],
    zenith: [f32; 4],
    light_origin_area: [f32; 4],
    light_u: [f32; 4],
    light_v: [f32; 4],
    light_normal: [f32; 4],
    light_value: [f32; 4],
}

impl Params {
    pub(super) fn new(
        scene: &Scene,
        camera: &Camera,
        settings: RenderSettings,
        samples: [u32; 2],
        counts: [u32; 4],
    ) -> Self {
        let [target_spp, dispatch_spp] = samples;
        let (horizon, zenith, sky) = match scene.environment {
            Environment::Constant(rgb) => (rgb, rgb, 0),
            Environment::Sky { horizon, zenith } => (horizon, zenith, 1),
        };
        let mut params = Self {
            dispatch_spp,
            counts,
            flags: [
                scene.first_light_id as u32,
                u32::from(scene.light().is_some()) + u32::from(scene.runtime_light),
                sky,
                u32::from(scene.has_unsampled_radiance()),
            ],
            horizon: as_vec4(horizon, 0.0),
            zenith: as_vec4(zenith, 0.0),
            ..Self::zeroed()
        };
        params.update_frame(camera, settings, target_spp);
        if let Some(light) = scene.light() {
            params.light_origin_area = as_vec4(light.origin, light.area());
            params.light_u = as_vec4(light.edge_u, 0.0);
            params.light_v = as_vec4(light.edge_v, 0.0);
            params.light_normal = as_vec4(light.normal(), 0.0);
            params.light_value = as_vec4(light.radiance(), 0.0);
        }
        params
    }

    pub(super) fn set_light_position(&mut self, position: Vec3) -> Result<bool, &'static str> {
        if self.flags[1] != 2 {
            return Err("this scene has no runtime light");
        }
        if !position.is_finite() || position.y != self.light_origin_area[1] {
            return Err("runtime light must stay on its original plane");
        }
        let value = as_vec4(position, self.light_origin_area[3]);
        if value == self.light_origin_area {
            return Ok(false);
        }
        self.light_origin_area = value;
        Ok(true)
    }

    pub(super) fn triangle_count(&self) -> u32 {
        self.counts[1]
    }

    pub(super) fn update_frame(
        &mut self,
        camera: &Camera,
        settings: RenderSettings,
        target_spp: u32,
    ) {
        self.origin = as_vec4(camera.origin, 0.0);
        self.forward = as_vec4(camera.forward, 0.0);
        self.horizontal = as_vec4(camera.horizontal, 0.0);
        self.vertical = as_vec4(camera.vertical, 0.0);
        self.extent = [settings.width, settings.height];
        self.target_spp = target_spp;
        self.seed = settings.seed;
        self.bounce_cap = settings.bounce_cap;
        self.technique = match settings.technique {
            Technique::NextEvent => 0,
            Technique::BsdfOnly => 1,
        };
        self.view = match settings.view {
            View::Beauty => 0,
            View::DirectOnly => 1,
            View::Normals => 2,
            View::PrimitiveId => 3,
        };
    }
}

fn as_vec4(vec: Vec3, w: f32) -> [f32; 4] {
    [vec.x, vec.y, vec.z, w]
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(super) struct PackedMaterial {
    value: [f32; 3],
    kind: u32,
}

impl From<Material> for PackedMaterial {
    fn from(material: Material) -> Self {
        let (value, kind) = match material {
            Material::Diffuse { albedo } => (albedo, 0),
            Material::Mirror { reflectance } => (reflectance, 1),
            Material::Emissive { radiance } => (radiance, 2),
        };
        Self {
            value: value.to_array(),
            kind,
        }
    }
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(super) struct PackedSphere {
    center: [f32; 3],
    radius: f32,
    ids: [u32; 4],
}

pub(super) fn pack_spheres(scene: &Scene, flat: &FlatBvh) -> GpuResult<Vec<PackedSphere>> {
    let mut spheres = Vec::with_capacity(flat.stats().direct_spheres);
    for (id, surface) in scene.surfaces().iter().enumerate() {
        if let Geometry::Sphere(sphere) = surface.geometry {
            spheres.push(PackedSphere {
                center: sphere.center.to_array(),
                radius: sphere.radius,
                ids: [u32::try_from(id)?, u32::try_from(surface.material)?, 0, 0],
            });
        }
    }
    Ok(spheres)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn material_sphere_and_uniform_offsets_match_wgsl() {
        assert_eq!(
            (size_of::<PackedMaterial>(), align_of::<PackedMaterial>()),
            (16, 16)
        );
        assert_eq!(offset_of!(PackedMaterial, kind), 12);
        assert_eq!(
            (size_of::<PackedSphere>(), align_of::<PackedSphere>()),
            (32, 16)
        );
        assert_eq!(
            [
                offset_of!(PackedSphere, radius),
                offset_of!(PackedSphere, ids)
            ],
            [12, 16]
        );
        assert_eq!((size_of::<Params>(), align_of::<Params>()), (240, 16));
        let offsets = [
            offset_of!(Params, origin),
            offset_of!(Params, forward),
            offset_of!(Params, horizontal),
            offset_of!(Params, vertical),
            offset_of!(Params, extent),
            offset_of!(Params, target_spp),
            offset_of!(Params, dispatch_spp),
            offset_of!(Params, seed),
            offset_of!(Params, bounce_cap),
            offset_of!(Params, technique),
            offset_of!(Params, view),
            offset_of!(Params, counts),
            offset_of!(Params, flags),
            offset_of!(Params, horizon),
            offset_of!(Params, zenith),
            offset_of!(Params, light_origin_area),
            offset_of!(Params, light_u),
            offset_of!(Params, light_v),
            offset_of!(Params, light_normal),
            offset_of!(Params, light_value),
        ];
        assert_eq!(
            offsets,
            [
                0, 16, 32, 48, 64, 72, 76, 80, 84, 88, 92, 96, 112, 128, 144, 160, 176, 192, 208,
                224
            ]
        );
    }
}
