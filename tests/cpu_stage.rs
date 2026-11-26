use std::process::Command;

use lumen::bvh::BuildMethod;
use lumen::integrator::{PathEvent, RayKind, Technique};
use lumen::render::{CpuRenderer, RenderSettings, View, trace_pixel};
use lumen::scene::cornell;

fn settings() -> RenderSettings {
    RenderSettings {
        width: 32,
        height: 24,
        spp: 8,
        seed: 42,
        bounce_cap: 3,
        technique: Technique::NextEvent,
        view: View::Beauty,
        count_rays: true,
    }
}

#[test]
fn render_is_finite_nonblack_and_exact_across_thread_counts() {
    let settings = settings();
    let (scene, camera) = cornell(settings.aspect()).unwrap();
    let single = CpuRenderer::new(1)
        .unwrap()
        .render(&scene, &camera, settings)
        .unwrap();
    let multi = CpuRenderer::new(4)
        .unwrap()
        .render(&scene, &camera, settings)
        .unwrap();
    let uncounted = CpuRenderer::new(2)
        .unwrap()
        .render(
            &scene,
            &camera,
            RenderSettings {
                count_rays: false,
                ..settings
            },
        )
        .unwrap();
    assert_eq!(single.pixels(), multi.pixels());
    assert_eq!(single.pixels(), uncounted.pixels());
    assert_eq!(uncounted.ray_counts, None);
    assert_eq!(single.ray_counts, multi.ray_counts);
    let counts = single.ray_counts.unwrap();
    assert_eq!(counts.primary, 32 * 24 * 8);
    assert!(counts.continuation > 0 && counts.visibility > 0);
    assert!(single.pixels().iter().all(|p| p.is_finite()));
    assert!(single.pixels().iter().any(|p| p.x > 0.1));
}

#[test]
fn diagnostics_issue_single_primary_rays_and_reject_out_of_bounds_trace() {
    let settings = RenderSettings {
        view: View::Normals,
        ..settings()
    };
    let (scene, camera) = cornell(settings.aspect()).unwrap();
    let mut rays = 0;
    trace_pixel(&scene, &camera, settings, (0, 0), 0, |event| {
        if let PathEvent::Ray { kind, .. } = event {
            assert_eq!(kind, RayKind::Primary);
            rays += 1;
        }
    })
    .unwrap();
    assert_eq!(rays, 1);
    assert!(trace_pixel(&scene, &camera, settings, (32, 0), 0, |_| {}).is_err());
    assert!(trace_pixel(&scene, &camera, settings, (0, 0), 1, |_| {}).is_err());
}

#[test]
fn cli_exports_readable_png_ppm_and_linear_pfm() {
    let dir = std::env::temp_dir().join(format!("lumen-cpu-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut images = Vec::new();
    for extension in ["png", "ppm", "pfm"] {
        let path = dir.join(format!("cornell.{extension}"));
        let result = Command::new(env!("CARGO_BIN_EXE_cpu"))
            .args([
                "--width",
                "9",
                "--height",
                "7",
                "--spp",
                "4",
                "--threads",
                "2",
                "--output",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        images.push(std::fs::read(&path).unwrap());
        std::fs::remove_file(path).unwrap();
    }
    std::fs::remove_dir(dir).unwrap();
    let png = image::load_from_memory(&images[0]).unwrap().to_rgb8();
    assert_eq!(png.dimensions(), (9, 7));
    let ppm = images[1].strip_prefix(b"P6\n9 7\n255\n").unwrap();
    assert_eq!(png.as_raw(), ppm);

    let data = images[2].strip_prefix(b"PF\n9 7\n-1.0\n").unwrap();
    assert_eq!(data.len(), 9 * 7 * 3 * 4);
    let settings = RenderSettings {
        width: 9,
        height: 7,
        spp: 4,
        ..settings()
    };
    let (scene, camera) = cornell(settings.aspect()).unwrap();
    let frame = CpuRenderer::new(1)
        .unwrap()
        .render(&scene, &camera, settings)
        .unwrap();
    for (pixel, bytes) in frame
        .pixels()
        .chunks_exact(9)
        .rev()
        .flatten()
        .zip(data.chunks_exact(12))
    {
        for (channel, stored) in pixel.to_array().into_iter().zip(bytes.chunks_exact(4)) {
            assert_eq!(stored, channel.to_le_bytes());
        }
    }
}

#[test]
fn packed_bvh_preserves_cornell_radiance_and_shadow_queries() {
    let settings = settings();
    let (mut scene, camera) = cornell(settings.aspect()).unwrap();
    let renderer = CpuRenderer::new(1).unwrap();
    let brute = renderer.render(&scene, &camera, settings).unwrap();
    for method in [BuildMethod::Median, BuildMethod::Sah] {
        scene.enable_bvh(method).unwrap();
        let accelerated = renderer.render(&scene, &camera, settings).unwrap();
        assert_eq!(accelerated.pixels(), brute.pixels());
        assert_eq!(accelerated.ray_counts, brute.ray_counts);
    }
}

#[test]
fn mixed_primitive_ties_and_triangle_edges_keep_the_first_id() {
    use lumen::bvh::Bvh;
    use lumen::geometry::{Sphere, Triangle};
    use lumen::math::{Ray, Vec3};
    use lumen::scene::{Geometry, Surface};

    let a = Vec3::new(-1.0, -1.0, 0.0);
    let b = Vec3::new(1.0, -1.0, 0.0);
    let c = Vec3::new(1.0, 1.0, 0.0);
    let d = Vec3::new(-1.0, 1.0, 0.0);
    let front = Surface {
        geometry: Geometry::Triangle(Triangle::new(a, b, c).unwrap()),
        material: 0,
    };
    let shared_edge = Surface {
        geometry: Geometry::Triangle(Triangle::new(a, c, d).unwrap()),
        material: 0,
    };
    let sphere = Surface {
        geometry: Geometry::Sphere(Sphere::new(Vec3::new(0.0, 0.0, -1.0), 1.0).unwrap()),
        material: 0,
    };
    let ray = Ray::new(Vec3::new(0.0, 0.0, 3.0), Vec3::new(0.0, 0.0, -1.0));
    let surfaces = [
        front,
        sphere,
        shared_edge,
        front,
        front,
        shared_edge,
        shared_edge,
    ];
    for method in [BuildMethod::Median, BuildMethod::Sah] {
        let tree = Bvh::build(&surfaces, method).unwrap();
        let flat = tree.flatten(1).unwrap();
        assert_eq!(tree.closest_hit(ray, 0.0, 3.0).unwrap().id, 0);
        assert_eq!(flat.closest_hit(ray, 0.0, 3.0).unwrap().id, 0);
        assert!(flat.occluded(ray, 0.0, 3.0));
        assert!(!flat.occluded(ray, 0.0, 3.0_f32.next_down()));
        assert_ne!(flat.closest_hit(ray, 3.0, 10.0).unwrap().id, 0);
    }
}
