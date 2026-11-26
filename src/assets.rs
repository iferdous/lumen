use std::error::Error;
use std::path::Path;

use crate::camera::Camera;
use crate::geometry::Triangle;
use crate::math::Vec3;
use crate::scene::{Environment, Geometry, Material, QuadLight, Scene, Surface};

pub const SPONZA_OBJ: &str = "assets/raw/crytek_sponza/sponza.obj";
pub const SPONZA_SCALE: f32 = 0.01;
const FALLBACK_COLOUR: Vec3 = Vec3::new(0.65, 0.62, 0.57);
const SKY: Environment = Environment::Sky {
    horizon: Vec3::new(0.18, 0.21, 0.25),
    zenith: Vec3::new(0.48, 0.59, 0.78),
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub mesh_groups: usize,
    pub source_materials: usize,
    pub candidate_triangles: usize,
    pub loaded_triangles: usize,
    pub rejected_triangles: usize,
    pub fallback_triangles: usize,
}

pub fn load_sponza(
    path: &Path,
    aspect: f32,
) -> Result<(Scene, Camera, ImportReport), Box<dyn Error + Send + Sync>> {
    let options = tobj::LoadOptions {
        triangulate: true,
        ignore_points: true,
        ignore_lines: true,
        ..Default::default()
    };
    let (models, mtl) =
        tobj::load_obj(path, &options).map_err(|err| format!("OBJ {}: {err}", path.display()))?;
    let source_materials = match mtl {
        Ok(materials) => materials,
        Err(tobj::LoadError::OpenFileFailed) => Vec::new(),
        Err(err) => return Err(format!("MTL for {}: {err}", path.display()).into()),
    };

    let mut materials = vec![Material::Diffuse {
        albedo: FALLBACK_COLOUR,
    }];
    let mut material_ids = Vec::with_capacity(source_materials.len());
    for source in &source_materials {
        let id = source
            .diffuse
            .filter(|rgb| rgb.iter().all(|channel| channel.is_finite()))
            .map_or(0, |rgb| {
                let [x, y, z] = rgb.map(|channel| channel.clamp(0.0, 1.0));
                let id = materials.len();
                materials.push(Material::Diffuse {
                    albedo: Vec3::new(x, y, z),
                });
                id
            });
        material_ids.push(id);
    }

    let mut surfaces = Vec::new();
    let mut report = ImportReport {
        mesh_groups: models.len(),
        source_materials: source_materials.len(),
        ..Default::default()
    };
    for model in models {
        let mesh = model.mesh;
        let material = mesh
            .material_id
            .and_then(|id| material_ids.get(id).copied())
            .unwrap_or(0);
        let positions: Vec<_> = mesh
            .positions
            .chunks_exact(3)
            .map(|p| Vec3::new(p[0], p[1], p[2]) * SPONZA_SCALE)
            .collect();

        let faces = mesh.indices.chunks_exact(3);
        if !faces.remainder().is_empty() {
            return Err(format!("OBJ mesh {} was not triangulated", model.name).into());
        }
        for face in faces {
            report.candidate_triangles += 1;
            let [a, b, c] = [face[0], face[1], face[2]].map(|i| positions.get(i as usize).copied());
            let (Some(a), Some(b), Some(c)) = (a, b, c) else {
                return Err(format!("OBJ mesh {} has an invalid vertex index", model.name).into());
            };
            match Triangle::new(a, b, c) {
                Ok(triangle) => {
                    surfaces.push(Surface {
                        geometry: Geometry::Triangle(triangle),
                        material,
                    });
                    report.loaded_triangles += 1;
                    report.fallback_triangles += usize::from(material == 0);
                }
                Err(_) => report.rejected_triangles += 1,
            }
        }
    }
    if surfaces.is_empty() {
        return Err(format!("OBJ {} has no valid triangles", path.display()).into());
    }

    // A fixed area source over the roof supplies a sampling target through the atrium opening.
    let light = QuadLight::new(
        Vec3::new(-14.0, 16.0, -5.5),
        Vec3::new(28.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 11.0),
        Vec3::new(6.0, 5.7, 5.4),
    )?;
    let camera = Camera::look_at(
        Vec3::new(-10.0, 2.2, -0.35),
        Vec3::new(9.0, 4.5, 0.4),
        Vec3::new(0.0, 1.0, 0.0),
        50.0,
        aspect,
    )?;
    Ok((
        Scene::with_environment(materials, surfaces, Some(light), SKY)?,
        camera,
        report,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obj_import_triangulates_scales_and_counts_dropped_faces() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/obj/mixed.obj");
        let (scene, _, report) = load_sponza(&path, 4.0 / 3.0).unwrap();
        assert_eq!(report.source_materials, 2);
        assert_eq!(report.candidate_triangles, 4);
        assert_eq!(report.loaded_triangles, 3);
        assert_eq!(report.rejected_triangles, 1);
        assert_eq!(report.fallback_triangles, 1);
        assert_eq!(scene.surfaces().len(), 3 + 2);
        let Geometry::Triangle(first) = scene.surfaces()[0].geometry else {
            panic!("expected imported triangle");
        };
        assert_eq!(first.vertices()[1], Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(scene.surfaces()[0].material, 1);
        assert_eq!(scene.surfaces()[2].material, 0);
    }

    #[test]
    fn sponza_import_reports_missing_source_path() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/obj/absent.obj");
        let error = load_sponza(&path, 1.0).unwrap_err().to_string();
        assert!(error.contains("absent.obj"), "{error}");
    }
}
