use std::error::Error;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::PathBuf;

use clap::Parser;
use lumen::camera::CameraPose;
use lumen::motion::{MotionPath, PATHS};
use lumen::scene::{Geometry, Material, Scene, cornell};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
const SETTINGS: &str = include_str!("../../benchmarks/paths/stage7-v1.json");

#[derive(Parser)]
#[command(about = "Export the exact Cornell fixture and camera path for browser benchmarks")]
struct Args {
    /// Directory for the scene manifest and little-endian camera table.
    output: PathBuf,
}

fn main() -> Result<()> {
    let output = Args::parse().output;
    let settings: Value = serde_json::from_str(SETTINGS)?;
    let paths: Value = serde_json::from_str(PATHS)?;
    let extent = [
        settings["extent"][0].as_u64().ok_or("missing width")? as u32,
        settings["extent"][1].as_u64().ok_or("missing height")? as u32,
    ];
    let rate = settings["pose_tick_hz"]
        .as_u64()
        .ok_or("missing pose rate")? as u32;
    let cycle = paths["cornell"]["cycle_seconds"]
        .as_u64()
        .ok_or("missing Cornell period")? as u32;
    let (scene, start) = cornell(extent[0] as f32 / extent[1] as f32)?;
    let motion = MotionPath::load("cornell")?;
    let start = CameraPose::from_camera(start);
    verify_crops(&settings, start, &motion, &scene, extent)?;
    let light = scene.light().ok_or("Cornell has no emitter")?;
    let materials: Result<Vec<_>> = scene
        .materials()
        .iter()
        .map(|material| match material {
            Material::Diffuse { albedo } => Ok(json!({"diffuse": albedo.to_array()})),
            Material::Emissive { radiance } => Ok(json!({"emission": radiance.to_array()})),
            _ => Err("unsupported Cornell benchmark material".into()),
        })
        .collect();
    let triangles: Result<Vec<_>> = scene
        .surfaces()
        .iter()
        .enumerate()
        .map(|(primitive, surface)| match surface.geometry {
            Geometry::Triangle(triangle) => Ok(json!({
                "material": surface.material,
                "vertices": triangle.vertices().map(|point| point.to_array()),
                // The five convex room faces cannot occlude interior light segments.
                // Only the two blocks, triangles 10–33, cast interior shadows.
                "casts_interior_shadow": (10..34).contains(&primitive),
            })),
            _ => Err("unsupported Cornell benchmark geometry".into()),
        })
        .collect();
    fs::create_dir_all(&output)?;
    let mut poses = BufWriter::new(File::create(output.join("camera.f32"))?);
    for tick in 0..cycle * rate {
        let camera = motion
            .pose(start, tick as f32 / rate as f32)
            .camera(extent)?;
        for x in camera
            .origin()
            .to_array()
            .into_iter()
            .chain(camera.forward().to_array())
        {
            poses.write_all(&x.to_le_bytes())?;
        }
    }
    poses.flush()?;
    let fixture = json!({
        "id": "cornell-procedural-v1",
        "extent": extent,
        "vertical_fov_degrees": start.fov,
        "path_id": paths["id"],
        "cycle_ticks": cycle * rate,
        "camera_file": "camera.f32",
        "camera_columns": ["eye_x", "eye_y", "eye_z", "forward_x", "forward_y", "forward_z"],
        "material_colors": "linear sRGB",
        "background": scene.background(start.horizontal()).to_array(),
        "materials": materials?,
        "triangles": triangles?,
        "emitter": {
            "origin": light.sample(0.0, 0.0).to_array(),
            "u": (light.sample(1.0, 0.0) - light.sample(0.0, 0.0)).to_array(),
            "v": (light.sample(0.0, 1.0) - light.sample(0.0, 0.0)).to_array(),
            "normal": light.normal().to_array(),
            "area": light.area(),
            "radiance": light.radiance().to_array(),
        },
    });
    fs::write(
        output.join("fixture.json"),
        serde_json::to_string_pretty(&fixture)? + "\n",
    )?;
    Ok(())
}

fn verify_crops(
    settings: &Value,
    start: CameraPose,
    motion: &MotionPath,
    scene: &Scene,
    [width, height]: [u32; 2],
) -> Result<()> {
    let captures = settings["captures"]
        .as_array()
        .ok_or("missing capture list")?;
    for pose in captures {
        let id = pose["id"].as_str().ok_or("missing pose ID")?;
        let seconds = pose["seconds"].as_f64().ok_or("missing pose time")?;
        let camera = motion.pose(start, seconds as f32).camera([width, height])?;
        for (name, triangles) in [("floor", 0..2), ("back_wall", 4..6)] {
            let value = &settings["regions"][name];
            let coords = value
                .as_array()
                .or_else(|| value[id].as_array())
                .ok_or("missing ROI")?;
            let bounds: Option<Vec<_>> = coords.iter().map(|value| value.as_u64()).collect();
            let [x0, y0, x1, y1]: [u64; 4] = bounds
                .ok_or("noninteger ROI")?
                .try_into()
                .map_err(|_| "ROI needs four coordinates")?;
            if x0 >= x1 || y0 >= y1 || x1 > u64::from(width) || y1 > u64::from(height) {
                return Err(format!("{id}/{name}: ROI lies outside the film").into());
            }
            for y in y0..y1 {
                for x in x0..x1 {
                    let ray = camera.ray(
                        (x as f32 + 0.5) / width as f32,
                        (y as f32 + 0.5) / height as f32,
                    );
                    let id = scene
                        .closest_hit(ray, 0.0, f32::INFINITY)
                        .map(|hit| hit.primitive_id);
                    if !id.is_some_and(|id| triangles.contains(&id)) {
                        return Err(format!(
                            "ROI {name} leaves its surface at ({x}, {y}) in {pose}"
                        )
                        .into());
                    }
                }
            }
        }
    }
    Ok(())
}
