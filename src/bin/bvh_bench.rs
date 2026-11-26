//! Reproducible Stage 2 correctness and throughput harness.
use std::error::Error;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use clap::Parser;
use lumen::assets::{SPONZA_OBJ, load_sponza};
use lumen::bvh::{
    BuildMethod, Bvh, FlatBvh, PackedNode, PackedTriangle, PrimitiveHit, STACK_CAPACITY,
};
use lumen::camera::Camera;
use lumen::geometry::{Aabb, Triangle};
use lumen::math::{Ray, Vec3};
use lumen::sampling::SampleRng;
use lumen::scene::{Geometry, Material, Scene, Surface, cornell};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
const SEED: u32 = 2_026_112;
const VALIDATION_RAYS: u32 = 1_000;
const ASPECT: f32 = 4.0 / 3.0;
const T_ABS: f32 = 1.0e-5;
const T_REL: f32 = 1.0e-6;
const STORAGE_LIMIT: u64 = 128 << 20;
const BUFFER_LIMIT: u64 = 256 << 20;

#[derive(Parser)]
#[command(about = "Validate and measure the Stage 2 triangle BVH")]
struct Args {
    #[arg(long, default_value = SPONZA_OBJ)]
    obj: PathBuf,
    #[arg(long, default_value = "out/stage-2")]
    output: PathBuf,
    #[arg(long, default_value_t = 4096, value_parser = clap::value_parser!(u32).range(1..))]
    rays: u32,
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u32).range(1..))]
    trials: u32,
    /// Run the built-in correctness fixtures without the external asset.
    #[arg(long)]
    skip_sponza: bool,
}

#[derive(Clone, Copy, Debug)]
struct Probe {
    ray: Ray,
    t_min: f32,
    shadow_t_max: f32,
    label: &'static str,
}

struct Variant {
    label: &'static str,
    tree: Bvh,
    flat: FlatBvh,
    build_seconds: f64,
    flatten_seconds: f64,
}

impl Variant {
    fn build(scene: &Scene, label: &'static str, method: BuildMethod) -> Result<Self> {
        let start = Instant::now();
        let tree = Bvh::build(scene.surfaces(), method)?;
        let build_seconds = start.elapsed().as_secs_f64();
        let start = Instant::now();
        let flat = tree.flatten(scene.materials().len())?;
        let flatten_seconds = start.elapsed().as_secs_f64();
        flat.validate_buffer_limits(STORAGE_LIMIT, BUFFER_LIMIT)?;
        Ok(Self {
            label,
            tree,
            flat,
            build_seconds,
            flatten_seconds,
        })
    }

    fn layout_report(&self) -> Value {
        let stats = self.flat.stats();
        json!({
            "method": self.label,
            "build_seconds": self.build_seconds,
            "flatten_and_validate_seconds": self.flatten_seconds,
            "nodes": stats.nodes,
            "leaves": stats.leaves,
            "triangles": stats.triangles,
            "direct_spheres": stats.direct_spheres,
            "max_depth": stats.max_depth,
            "max_leaf_size": stats.max_leaf_size,
            "max_pending_bound": self.flat.stack_bound(),
            "node_bytes": size_of_val(self.flat.nodes()),
            "triangle_bytes": size_of_val(self.flat.triangles()),
        })
    }
}

fn dense_fixture() -> Result<(Scene, Camera)> {
    let mut surfaces = Vec::with_capacity(12_288);
    for layer in 0..2 {
        for z in 0..48 {
            for x in 0..64 {
                let x_pos = (x as f32 - 32.0) * 0.25;
                let z_pos = (z as f32 - 24.0) * 0.25;
                let y = ((x * 17 + z * 29) % 11) as f32 * 0.007 - layer as f32;
                let a = Vec3::new(x_pos, y, z_pos);
                let b = a + Vec3::new(0.0, 0.0, 0.25);
                let c = a + Vec3::new(0.25, 0.0, 0.25);
                let d = a + Vec3::new(0.25, 0.0, 0.0);
                for (v1, v2) in [(b, c), (c, d)] {
                    surfaces.push(Surface {
                        geometry: Geometry::Triangle(Triangle::new(a, v1, v2)?),
                        material: 0,
                    });
                }
            }
        }
    }
    let scene = Scene::new(
        vec![Material::Diffuse {
            albedo: Vec3::splat(0.65),
        }],
        surfaces,
        None,
        Vec3::ONE,
    )?;
    let camera = Camera::look_at(
        Vec3::new(0.0, 10.0, 8.0),
        Vec3::ZERO,
        Vec3::new(0.0, 1.0, 0.0),
        49.0,
        ASPECT,
    )?;
    Ok((scene, camera))
}

fn probes(camera: &Camera, bounds: Aabb, seed: u32, count: u32) -> Vec<Probe> {
    let extent = bounds.extent();
    let center = bounds.centroid();
    let diameter = extent.length();
    (0..count)
        .map(|index| {
            let mut rng = SampleRng::new(seed, index, 0);
            let fractional = Vec3::new(rng.uniform(), rng.uniform(), rng.uniform());
            let inside = bounds.min + fractional * extent;
            let direction = (fractional - Vec3::splat(0.5))
                .try_unit()
                .unwrap_or(Vec3::new(1.0, 0.0, 0.0));
            let outside = center + direction * diameter;
            let (ray, label) = match index % 4 {
                0 => (camera.ray(rng.uniform(), rng.uniform()), "camera"),
                1 => {
                    let random = Vec3::new(rng.uniform(), rng.uniform(), rng.uniform());
                    let direction = (random - Vec3::splat(0.5)).try_unit().unwrap_or(direction);
                    (Ray::new(inside, direction), "inside")
                }
                2 => (
                    Ray::new(outside, (inside - outside).try_unit().unwrap()),
                    "entering",
                ),
                _ => (Ray::new(outside, direction), "outward"),
            };
            let t_min = if index % 7 == 0 {
                0.0025 * diameter
            } else {
                0.0
            };
            let shadow_t_max = diameter * (0.02 + 0.65 * rng.uniform());
            Probe {
                ray,
                t_min,
                shadow_t_max,
                label,
            }
        })
        .collect()
}

fn boundary_probes(scene: &Scene, camera: &Camera, bounds: Aabb) -> Vec<Probe> {
    let center = bounds.centroid();
    let distance = bounds.extent().length();
    let mut cases = Vec::new();
    let mut push = |ray, t_min, shadow_t_max, label| {
        cases.push(Probe {
            ray,
            t_min,
            shadow_t_max,
            label,
        })
    };
    for (u, v) in [(0.5, 0.5), (0.0, 0.0), (1.0, 1.0), (0.5, 1.0)] {
        push(camera.ray(u, v), 0.0, distance * 0.35, "fixed primary");
    }
    for axis in [
        Vec3::new(1.0, 0.0, -0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(-0.0, 0.0, 1.0),
    ] {
        push(
            Ray::new(center, axis),
            0.0,
            distance * 0.1,
            "axis-aligned inside",
        );
        push(
            Ray::new(center - axis * distance, axis),
            0.0,
            distance * 1.1,
            "axis-aligned entering",
        );
        push(
            Ray::new(bounds.min, axis),
            0.0,
            distance * 0.5,
            "on slab boundary",
        );
    }
    if let Some([a, b, c]) = scene
        .surfaces()
        .iter()
        .find_map(|surface| match surface.geometry {
            Geometry::Triangle(triangle) => Some(triangle.vertices()),
            Geometry::Sphere(_) => None,
        })
    {
        let tangent = (b - a).try_unit().unwrap();
        let normal = (b - a).cross(c - a).try_unit().unwrap();
        let point = (a + b + c) / 3.0;
        let direction = (tangent + normal * 0.005).try_unit().unwrap();
        push(
            Ray::new(point - direction, direction),
            0.0,
            1.1,
            "grazing triangle",
        );
        push(
            Ray::new((a + b) * 0.5 + normal, -normal),
            0.5,
            1.0,
            "triangle edge and bounded segment",
        );
    }
    cases
}

fn brute(scene: &Scene, probe: Probe) -> Option<PrimitiveHit> {
    scene
        .closest_hit_brute(probe.ray, probe.t_min, f32::INFINITY)
        .map(|hit| PrimitiveHit {
            id: hit.primitive_id as u32,
            geometry: hit.geometry,
        })
}

fn validate(
    label: &str,
    scene: &Scene,
    variants: &[Variant; 2],
    cases: &[Probe],
    seeded: usize,
) -> Result<Value> {
    let mut hits = 0;
    let mut blocked = 0;
    let mut exact = 0;
    let mut max_delta = 0.0_f32;
    for (index, &probe) in cases.iter().enumerate() {
        let expected = brute(scene, probe);
        let shadow = scene.occluded_brute(probe.ray, probe.t_min, probe.shadow_t_max);
        hits += usize::from(expected.is_some());
        blocked += usize::from(shadow);
        for variant in variants {
            let (ray, t_min, upper) = (probe.ray, probe.t_min, f32::INFINITY);
            let tree = variant.tree.closest_hit(ray, t_min, upper);
            let flat = variant.flat.closest_hit(ray, t_min, upper);
            let tree_shadow = variant.tree.occluded(ray, t_min, probe.shadow_t_max);
            let flat_shadow = variant.flat.occluded(ray, t_min, probe.shadow_t_max);
            let mut equal = expected == flat;
            exact += usize::from(equal);
            if let (Some(want), Some(actual)) = (expected, flat) {
                let delta = (want.geometry.t - actual.geometry.t).abs();
                max_delta = max_delta.max(delta);
                equal = want.id == actual.id
                    && want.geometry.geometric_normal == actual.geometry.geometric_normal
                    && want.geometry.barycentric == actual.geometry.barycentric
                    && delta <= T_ABS + T_REL * want.geometry.t.abs();
            }
            if !equal || tree != flat || tree_shadow != shadow || flat_shadow != shadow {
                return Err(format!(
                    "{label} {} probe {index} ({}): {probe:?}, brute {expected:?}/{shadow}, tree {tree:?}/{tree_shadow}, flat {flat:?}/{flat_shadow}",
                    variant.label, probe.label,
                ).into());
            }
        }
    }
    assert!(
        hits > 0 && hits < cases.len(),
        "{label} should include hits and misses"
    );
    assert!(
        blocked > 0 && blocked < cases.len(),
        "{label} should include blocked and unblocked segments"
    );
    Ok(json!({
        "scene": label, "seeded_rays": seeded, "targeted_rays": cases.len() - seeded,
        "hits": hits, "misses": cases.len() - hits,
        "bounded_visibility_hits": blocked, "bounded_visibility_misses": cases.len() - blocked,
        "max_abs_distance_delta": max_delta, "exact_closest_comparisons": exact,
        "mismatches": 0,
    }))
}

fn study(label: &str, scene: &Scene, camera: &Camera) -> Result<(Value, [Variant; 2], Aabb)> {
    let variants = [
        Variant::build(scene, "median", BuildMethod::Median)?,
        Variant::build(scene, "sah", BuildMethod::Sah)?,
    ];
    let bounds = variants[0]
        .tree
        .triangle_bounds()
        .ok_or("validation scene has no triangles")?;
    let mut cases = probes(camera, bounds, SEED, VALIDATION_RAYS);
    cases.extend(boundary_probes(scene, camera, bounds));
    let validation = validate(label, scene, &variants, &cases, VALIDATION_RAYS as usize)?;
    eprintln!(
        "validated {label}: {} closest-hit and visibility probes per builder",
        cases.len()
    );
    Ok((
        json!({
            "validation": validation, "layouts": variants.iter().map(Variant::layout_report).collect::<Vec<_>>(),
            "world_bounds_m": [bounds.min.to_array(), bounds.max.to_array()],
        }),
        variants,
        bounds,
    ))
}

fn time_queries(cases: &[Probe], mut query: impl FnMut(Probe) -> u64) -> (f64, u64) {
    let start = Instant::now();
    let mut digest = 0_u64;
    for &probe in black_box(cases) {
        digest = digest.rotate_left(7) ^ query(probe);
    }
    (start.elapsed().as_secs_f64(), black_box(digest))
}

fn hit_digest(hit: Option<PrimitiveHit>) -> u64 {
    hit.map_or(u64::MAX, |hit| {
        (u64::from(hit.id) << 32) | u64::from(hit.geometry.t.to_bits())
    })
}

fn median(data: &[f64]) -> f64 {
    let mut sorted = data.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        (sorted[middle - 1] + sorted[middle]) * 0.5
    } else {
        sorted[middle]
    }
}

fn measure(
    scene: &Scene,
    variants: &[Variant; 2],
    cases: &[Probe],
    trials: u32,
) -> Result<(Vec<Value>, usize)> {
    let mut groups: [(Vec<f64>, Vec<f64>); 3] = std::array::from_fn(|_| (Vec::new(), Vec::new()));
    let mut expected = None;
    for trial in 0..trials {
        for step in 0..groups.len() {
            let index = (trial as usize + step) % groups.len();
            let (closest, visibility) = if index == 0 {
                (
                    time_queries(cases, |probe| hit_digest(brute(scene, probe))),
                    time_queries(cases, |probe| {
                        u64::from(scene.occluded_brute(probe.ray, probe.t_min, probe.shadow_t_max))
                    }),
                )
            } else {
                let flat = &variants[index - 1].flat;
                (
                    time_queries(cases, |probe| {
                        hit_digest(flat.closest_hit(probe.ray, probe.t_min, f32::INFINITY))
                    }),
                    time_queries(cases, |probe| {
                        u64::from(flat.occluded(probe.ray, probe.t_min, probe.shadow_t_max))
                    }),
                )
            };
            let digest = (closest.1, visibility.1);
            if *expected.get_or_insert(digest) != digest {
                return Err(
                    format!("timed ray corpus mismatch for method {index}, trial {trial}").into(),
                );
            }
            groups[index].0.push(closest.0);
            groups[index].1.push(visibility.0);
        }
        eprintln!("measured Sponza trial {}/{trials}", trial + 1);
    }
    let count = cases.len() as f64;
    let baseline = median(&groups[0].0) + median(&groups[0].1);
    let ratio = |index: usize| baseline / (median(&groups[index].0) + median(&groups[index].1));
    let chosen = if ratio(2) > ratio(1) { 1 } else { 0 };
    let rows = groups
        .into_iter()
        .enumerate()
        .map(|(index, (closest, visibility))| {
            let closest_median = median(&closest);
            let visibility_median = median(&visibility);
            let method = ["brute-force", "median-flat", "sah-flat"][index];
            json!({
                "method": method,
                "closest_seconds": closest, "bounded_visibility_seconds": visibility,
                "closest_queries_per_second": count / closest_median,
                "bounded_visibility_queries_per_second": count / visibility_median,
                "combined_queries_per_second": 2.0 * count / (closest_median + visibility_median),
                "combined_speedup": baseline / (closest_median + visibility_median),
            })
        })
        .collect();
    Ok((rows, chosen))
}

fn save_corpus(path: &Path, cases: &[Probe]) -> Result<()> {
    let mut bytes = Vec::with_capacity(cases.len() * 32);
    for probe in cases {
        let values = probe
            .ray
            .origin
            .to_array()
            .into_iter()
            .chain(probe.ray.direction.to_array())
            .chain([probe.t_min, probe.shadow_t_max]);
        for value in values {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

fn command(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn main() -> Result<()> {
    let args = Args::parse();
    std::fs::create_dir_all(&args.output)?;
    let start = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let power = || {
        command("pmset", &["-g", "batt"]).and_then(|text| text.lines().next().map(str::to_string))
    };
    let starting_power = power();
    let (cornell_scene, cornell_camera) = cornell(ASPECT)?;
    let (cornell, _, _) = study("cornell", &cornell_scene, &cornell_camera)?;
    let (dense_scene, dense_camera) = dense_fixture()?;
    let (dense, _, _) = study("dense-original-grid", &dense_scene, &dense_camera)?;
    let mut report = json!({
        "source_commit": command("git", &["rev-parse", "HEAD"]),
        "source_dirty": command("git", &["status", "--porcelain"]).map(|text| !text.is_empty()),
        "unix_timestamp": start,
        "host": {
            "architecture": std::env::consts::ARCH, "platform": std::env::consts::OS,
            "os_version": command("sw_vers", &["-productVersion"]),
            "os_build": command("sw_vers", &["-buildVersion"]),
            "cpu": command("sysctl", &["-n", "machdep.cpu.brand_string"]),
            "logical_cpus": std::thread::available_parallelism().ok().map(usize::from),
            "unified_memory_bytes": command("sysctl", &["-n", "hw.memsize"]).and_then(|s| s.parse::<u64>().ok()),
            "rustc": command("rustc", &["-Vv"]), "power_before": starting_power,
        },
        "conventions": {
            "validation_seed": SEED, "distance_abs_tolerance": T_ABS, "distance_rel_tolerance": T_REL,
            "tie_break": "lowest original primitive ID at exactly equal distance",
            "node_stride": size_of::<PackedNode>(), "triangle_stride": size_of::<PackedTriangle>(),
            "stack_capacity": STACK_CAPACITY, "storage_binding_limit_checked_bytes": STORAGE_LIMIT,
            "buffer_limit_checked_bytes": BUFFER_LIMIT,
        },
        "cornell": cornell, "dense_generated": dense,
    });

    if !args.skip_sponza {
        let before_import = Instant::now();
        let (scene, camera, imported) = load_sponza(&args.obj, ASPECT)?;
        let import_seconds = before_import.elapsed().as_secs_f64();
        let (mut sponza, variants, bounds) = study("sponza", &scene, &camera)?;
        let timing_seed = SEED.wrapping_add(1);
        let cases = probes(&camera, bounds, timing_seed, args.rays);
        save_corpus(&args.output.join("sponza-rays.bin"), &cases)?;
        let (rows, chosen) = measure(&scene, &variants, &cases, args.trials)?;
        if cfg!(target_endian = "little") {
            let flat = &variants[chosen].flat;
            std::fs::write(
                args.output.join("sponza-nodes.bin"),
                bytemuck::cast_slice(flat.nodes()),
            )?;
            std::fs::write(
                args.output.join("sponza-triangles.bin"),
                bytemuck::cast_slice(flat.triangles()),
            )?;
        }
        sponza["import"] = json!({
            "obj": args.obj, "seconds": import_seconds, "mesh_groups": imported.mesh_groups,
            "source_materials": imported.source_materials, "candidate_triangles": imported.candidate_triangles,
            "loaded_triangles": imported.loaded_triangles, "rejected_triangles": imported.rejected_triangles,
            "fallback_triangles": imported.fallback_triangles, "placed_emitter_triangles": 2,
        });
        let selected = &variants[chosen].flat;
        let closest_hits = cases
            .iter()
            .filter(|probe| {
                selected
                    .closest_hit(probe.ray, probe.t_min, f32::INFINITY)
                    .is_some()
            })
            .count();
        let visibility_hits = cases
            .iter()
            .filter(|probe| selected.occluded(probe.ray, probe.t_min, probe.shadow_t_max))
            .count();
        sponza["timing"] = json!({
            "threads": 1, "trials": args.trials, "seed": timing_seed, "rays_per_query_type": args.rays,
            "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
            "closest_hits": closest_hits, "bounded_visibility_hits": visibility_hits,
            "corpus_format": "eight little-endian f32 values per record: origin.xyz, direction.xyz, t_min, shadow_t_max",
            "combined_rate": "2 * rays / (median closest seconds + median bounded visibility seconds)",
            "rows": rows, "selected_builder": variants[chosen].label,
        });
        report["sponza"] = sponza;
    }
    report["host"]["power_after"] = json!(power());
    let path = args.output.join("stage-2-bvh.json");
    std::fs::write(&path, serde_json::to_string_pretty(&report)? + "\n")?;
    println!("wrote {}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_dense_fixture_has_expected_size_and_mixed_results() {
        let (scene, camera) = dense_fixture().unwrap();
        assert_eq!(scene.surfaces().len(), 12_288);
        let variants = [
            Variant::build(&scene, "median", BuildMethod::Median).unwrap(),
            Variant::build(&scene, "sah", BuildMethod::Sah).unwrap(),
        ];
        let bounds = variants[0].tree.triangle_bounds().unwrap();
        let probes = probes(&camera, bounds, SEED, 64);
        validate("dense", &scene, &variants, &probes, 64).unwrap();
    }
}
