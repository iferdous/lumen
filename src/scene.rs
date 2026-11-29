use crate::bvh::{BuildMethod, Bvh, FlatBvh};
use crate::camera::Camera;
use crate::geometry::{Sphere, SurfaceHit, Triangle};
use crate::math::{Ray, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Material {
    Diffuse { albedo: Vec3 },
    Mirror { reflectance: Vec3 },
    Emissive { radiance: Vec3 },
}

impl Material {
    fn is_valid(self) -> bool {
        match self {
            Self::Diffuse { albedo }
            | Self::Mirror {
                reflectance: albedo,
            } => albedo
                .to_array()
                .into_iter()
                .all(|c| (0.0..=1.0).contains(&c)),
            Self::Emissive { radiance } => nonnegative_finite(radiance),
        }
    }
}

fn nonnegative_finite(value: Vec3) -> bool {
    value
        .to_array()
        .into_iter()
        .all(|c| c >= 0.0 && c.is_finite())
}

#[derive(Clone, Copy, Debug)]
pub enum Geometry {
    Triangle(Triangle),
    Sphere(Sphere),
}

impl Geometry {
    #[inline]
    pub(crate) fn intersect(self, ray: Ray, t_min: f32, t_max: f32) -> Option<SurfaceHit> {
        match self {
            Self::Triangle(triangle) => triangle.intersect(ray, t_min, t_max),
            Self::Sphere(sphere) => sphere.intersect(ray, t_min, t_max),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub geometry: Geometry,
    pub material: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct QuadLight {
    pub(crate) origin: Vec3,
    pub(crate) edge_u: Vec3,
    pub(crate) edge_v: Vec3,
    normal: Vec3,
    area: f32,
    radiance: Vec3,
}

impl QuadLight {
    pub fn new(
        origin: Vec3,
        edge_u: Vec3,
        edge_v: Vec3,
        radiance: Vec3,
    ) -> Result<Self, &'static str> {
        if !nonnegative_finite(radiance) {
            return Err("emission must be finite and nonnegative");
        }
        let cross = edge_u.cross(edge_v);
        let area = cross.length();
        if !area.is_finite() || area <= 0.0 || !origin.is_finite() {
            return Err("invalid emitter quad");
        }
        Ok(Self {
            origin,
            edge_u,
            edge_v,
            normal: cross / area,
            area,
            radiance,
        })
    }

    pub fn sample(self, u: f32, v: f32) -> Vec3 {
        self.origin + self.edge_u * u + self.edge_v * v
    }

    pub fn normal(self) -> Vec3 {
        self.normal
    }
    pub fn area(self) -> f32 {
        self.area
    }
    pub fn radiance(self) -> Vec3 {
        self.radiance
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub primitive_id: usize,
    pub material: Material,
    pub geometry: SurfaceHit,
    pub front_face: bool,
    pub registered_light: bool,
}

impl Hit {
    pub fn facing_normal(self) -> Vec3 {
        if self.front_face {
            self.geometry.geometric_normal
        } else {
            -self.geometry.geometric_normal
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Environment {
    Constant(Vec3),
    Sky { horizon: Vec3, zenith: Vec3 },
}

impl Environment {
    fn is_valid(self) -> bool {
        match self {
            Self::Constant(value) => nonnegative_finite(value),
            Self::Sky { horizon, zenith } => {
                nonnegative_finite(horizon) && nonnegative_finite(zenith)
            }
        }
    }

    fn has_radiance(self) -> bool {
        match self {
            Self::Constant(value) => value != Vec3::ZERO,
            Self::Sky { horizon, zenith } => horizon != Vec3::ZERO || zenith != Vec3::ZERO,
        }
    }

    pub fn radiance(self, direction: Vec3) -> Vec3 {
        match self {
            Self::Constant(value) => value,
            Self::Sky { horizon, zenith } => {
                let up = direction.y.clamp(0.0, 1.0);
                horizon * (1.0 - up) + zenith * up
            }
        }
    }
}

#[derive(Debug)]
pub struct Scene {
    materials: Vec<Material>,
    surfaces: Vec<Surface>,
    light: Option<QuadLight>,
    pub(crate) first_light_id: usize,
    pub(crate) runtime_light: bool,
    has_unsampled_radiance: bool,
    pub(crate) environment: Environment,
    acceleration: Option<FlatBvh>,
}

impl Scene {
    /// The registered emitter is appended as two triangles. Additional emissive
    /// surfaces can present to BSDF paths without being part of the light sampler.
    pub fn new(
        materials: Vec<Material>,
        surfaces: Vec<Surface>,
        light: Option<QuadLight>,
        background: Vec3,
    ) -> Result<Self, &'static str> {
        Self::with_environment(
            materials,
            surfaces,
            light,
            Environment::Constant(background),
        )
    }

    pub fn with_environment(
        mut materials: Vec<Material>,
        mut surfaces: Vec<Surface>,
        light: Option<QuadLight>,
        environment: Environment,
    ) -> Result<Self, &'static str> {
        if !environment.is_valid() || materials.iter().any(|material| !material.is_valid()) {
            return Err("invalid linear scene colour or material");
        }
        if surfaces
            .iter()
            .any(|surface| surface.material >= materials.len())
        {
            return Err("invalid surface material index");
        }
        let first_light_id = surfaces.len();
        let has_unsampled_radiance = environment.has_radiance()
            || surfaces.iter().any(|surface| {
                matches!(materials[surface.material], Material::Emissive { radiance } if radiance != Vec3::ZERO)
            });
        if let Some(light) = light {
            let material = materials.len();
            materials.push(Material::Emissive {
                radiance: light.radiance,
            });
            add_quad(
                &mut surfaces,
                [
                    light.sample(0.0, 0.0),
                    light.sample(1.0, 0.0),
                    light.sample(1.0, 1.0),
                    light.sample(0.0, 1.0),
                ],
                material,
            )?;
        }
        Ok(Self {
            materials,
            surfaces,
            light,
            first_light_id,
            runtime_light: false,
            has_unsampled_radiance,
            environment,
            acceleration: None,
        })
    }

    pub fn materials(&self) -> &[Material] {
        &self.materials
    }

    pub fn enable_bvh(&mut self, method: BuildMethod) -> Result<&FlatBvh, &'static str> {
        let tree = Bvh::build(&self.surfaces, method)?;
        let flat = tree.flatten(self.materials.len())?;
        Ok(self.acceleration.insert(flat))
    }

    pub fn surfaces(&self) -> &[Surface] {
        &self.surfaces
    }
    pub fn light(&self) -> Option<QuadLight> {
        self.light
    }

    /// Replace the registered emitter and its visible geometry as one scene update.
    pub fn with_light(&self, light: Option<QuadLight>) -> Result<Self, &'static str> {
        let material_count = self.materials.len() - usize::from(self.light.is_some());
        let mut scene = Self::with_environment(
            self.materials[..material_count].to_vec(),
            self.surfaces[..self.first_light_id].to_vec(),
            light,
            self.environment,
        )?;
        scene.runtime_light = self.runtime_light && light.is_some();
        Ok(scene)
    }

    pub(crate) fn has_unsampled_radiance(&self) -> bool {
        self.has_unsampled_radiance
    }

    pub fn background(&self, direction: Vec3) -> Vec3 {
        self.environment.radiance(direction)
    }

    pub fn closest_hit(&self, ray: Ray, t_min: f32, t_max: f32) -> Option<Hit> {
        if let Some(flat) = &self.acceleration {
            return flat
                .closest_hit(ray, t_min, t_max)
                .map(|hit| self.resolve_hit(hit.id as usize, hit.geometry, ray));
        }
        self.closest_hit_brute(ray, t_min, t_max)
    }

    pub fn closest_hit_brute(&self, ray: Ray, t_min: f32, t_max: f32) -> Option<Hit> {
        let mut best = None;
        let mut upper = t_max;
        for (primitive_id, surface) in self.surfaces.iter().enumerate() {
            if let Some(hit) = surface.geometry.intersect(ray, t_min, upper)
                && (best.is_none() || hit.t < upper)
            {
                upper = hit.t;
                best = Some((primitive_id, hit));
            }
        }
        best.map(|(id, geometry)| self.resolve_hit(id, geometry, ray))
    }

    fn resolve_hit(&self, primitive_id: usize, geometry: SurfaceHit, ray: Ray) -> Hit {
        Hit {
            primitive_id,
            material: self.materials[self.surfaces[primitive_id].material],
            front_face: ray.direction.dot(geometry.geometric_normal) < 0.0,
            registered_light: primitive_id >= self.first_light_id,
            geometry,
        }
    }

    pub fn occluded(&self, ray: Ray, t_min: f32, t_max: f32) -> bool {
        self.acceleration.as_ref().map_or_else(
            || self.occluded_brute(ray, t_min, t_max),
            |flat| flat.occluded(ray, t_min, t_max),
        )
    }

    pub fn occluded_brute(&self, ray: Ray, t_min: f32, t_max: f32) -> bool {
        self.surfaces
            .iter()
            .any(|surface| surface.geometry.intersect(ray, t_min, t_max).is_some())
    }
}

fn add_quad(
    surfaces: &mut Vec<Surface>,
    [a, b, c, d]: [Vec3; 4],
    material: usize,
) -> Result<(), &'static str> {
    let first = Triangle::new(a, b, c)?;
    let second = Triangle::new(a, c, d)?;
    for triangle in [first, second] {
        surfaces.push(Surface {
            geometry: Geometry::Triangle(triangle),
            material,
        });
    }
    Ok(())
}

fn add_block(
    surfaces: &mut Vec<Surface>,
    center: Vec3,
    width: f32,
    depth: f32,
    height: f32,
    yaw_degrees: f32,
    material: usize,
) -> Result<(), &'static str> {
    let (sin, cos) = yaw_degrees.to_radians().sin_cos();
    let u = Vec3::new(cos, 0.0, -sin) * (width * 0.5);
    let v = Vec3::new(sin, 0.0, cos) * (depth * 0.5);
    let bottom = [
        center - u - v,
        center + u - v,
        center + u + v,
        center - u + v,
    ];
    let top = bottom.map(|p| p + Vec3::new(0.0, height, 0.0));
    add_quad(surfaces, bottom, material)?;
    add_quad(surfaces, [top[0], top[3], top[2], top[1]], material)?;
    for index in 0..4 {
        let next = (index + 1) % 4;
        add_quad(
            surfaces,
            [bottom[index], top[index], top[next], bottom[next]],
            material,
        )?;
    }
    Ok(())
}

pub(crate) const CORNELL_HALF_WIDTH: f32 = 1.4;
const CORNELL_HEIGHT: f32 = 2.8;
const CORNELL_CAMERA: Vec3 = Vec3::new(0.0, 1.45, 4.95);
const CORNELL_TARGET: Vec3 = Vec3::new(0.0, 1.21, 0.0);
const CORNELL_FOV_DEGREES: f32 = 36.5;

/// Original metre-scale fixture inspired by Cornell's interreflection experiments.
/// The five room quads face inward, the two blocks face outward.
pub fn cornell(aspect: f32) -> Result<(Scene, Camera), &'static str> {
    let h = CORNELL_HALF_WIDTH;
    let y = CORNELL_HEIGHT;
    let a = Vec3::new(-h, 0.0, -h);
    let b = Vec3::new(h, 0.0, -h);
    let c = Vec3::new(h, 0.0, h);
    let d = Vec3::new(-h, 0.0, h);
    let up = Vec3::new(0.0, 1.0, 0.0);
    let [e, f, g, k] = [a, b, c, d].map(|point| point + up * y);

    let white = Material::Diffuse {
        albedo: Vec3::new(0.73, 0.72, 0.69),
    };
    let red = Material::Diffuse {
        albedo: Vec3::new(0.67, 0.065, 0.045),
    };
    let green = Material::Diffuse {
        albedo: Vec3::new(0.075, 0.52, 0.085),
    };
    let mut surfaces = Vec::with_capacity(34);
    for (quad, material) in [
        ([a, d, c, b], 0),
        ([e, f, g, k], 0),
        ([a, b, f, e], 0),
        ([a, e, k, d], 1),
        ([b, c, g, f], 2),
    ] {
        add_quad(&mut surfaces, quad, material)?;
    }
    add_block(
        &mut surfaces,
        Vec3::new(-0.63, 0.0, 0.48),
        0.69,
        0.70,
        0.72,
        -18.0,
        0,
    )?;
    add_block(
        &mut surfaces,
        Vec3::new(0.54, 0.0, -0.55),
        0.70,
        0.68,
        1.38,
        16.0,
        0,
    )?;
    let light = QuadLight::new(
        Vec3::new(-0.365, y - 0.02, -0.58),
        Vec3::new(0.73, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 0.62),
        Vec3::splat(15.0),
    )?;
    Ok((
        Scene::new(vec![white, red, green], surfaces, Some(light), Vec3::ZERO)?,
        Camera::look_at(
            CORNELL_CAMERA,
            CORNELL_TARGET,
            up,
            CORNELL_FOV_DEGREES,
            aspect,
        )?,
    ))
}

/// Same room and reference camera, with the registered light outside the GPU BVH.
pub fn cornell_playground(aspect: f32) -> Result<(Scene, Camera), &'static str> {
    let (mut scene, camera) = cornell(aspect)?;
    scene.runtime_light = true;
    Ok((scene, camera))
}

#[cfg(not(target_arch = "wasm32"))]
mod studio;
#[cfg(not(target_arch = "wasm32"))]
pub use studio::{StudioLight, studio_dial};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cornell_has_expected_count_winding_and_emitter() {
        let (scene, _) = cornell(4.0 / 3.0).unwrap();
        assert_eq!(scene.surfaces().len(), 36);
        let from_center = Vec3::new(0.0, 2.0, 0.0);
        for direction in [Vec3::new(-1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)] {
            let hit = scene
                .closest_hit(Ray::new(from_center, direction), 0.0, 10.0)
                .unwrap();
            assert!(hit.front_face);
            assert_eq!(hit.geometry.geometric_normal, -direction);
        }
        let light = scene.light().unwrap();
        let origin = light.sample(0.2, 0.8) + light.normal();
        let hit = scene
            .closest_hit(Ray::new(origin, -light.normal()), 0.0, 10.0)
            .unwrap();
        assert!(hit.registered_light && hit.front_face);
        assert_eq!(
            hit.material,
            Material::Emissive {
                radiance: light.radiance()
            }
        );
    }

    #[test]
    fn equal_hits_keep_first_primitive() {
        let surface = Surface {
            geometry: Geometry::Sphere(Sphere::new(Vec3::ZERO, 1.0).unwrap()),
            material: 0,
        };
        let scene = Scene::new(
            vec![Material::Diffuse { albedo: Vec3::ONE }],
            vec![surface, surface],
            None,
            Vec3::ZERO,
        )
        .unwrap();
        let ray = Ray::new(Vec3::new(0.0, 0.0, 2.0), Vec3::new(0.0, 0.0, -1.0));
        assert_eq!(scene.closest_hit(ray, 0.0, 1.0).unwrap().primitive_id, 0);
    }
}
