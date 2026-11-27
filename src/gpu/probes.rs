use bytemuck::{Pod, Zeroable};

use super::*;
use crate::integrator::Technique;
use crate::math::Ray;
use crate::render::View;
use crate::sampling::SampleRng;
use crate::scene::{Geometry, Material, QuadLight, Surface, cornell};

#[repr(C, align(16))]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Probe {
    a: [f32; 4],
    b: [f32; 4],
    tags: [u32; 4],
}

impl Probe {
    fn field(kind: u32, slot: u32, field: u32) -> Self {
        Self {
            tags: [kind, slot, field, 0],
            ..Self::zeroed()
        }
    }

    fn hit(ray: Ray, lower: f32, upper: f32) -> Self {
        Self {
            a: words(ray.origin, lower),
            b: words(ray.direction, upper),
            ..Self::field(1, 0, 0)
        }
    }
}

fn words(value: Vec3, last: f32) -> [f32; 4] {
    [value.x, value.y, value.z, last]
}

fn read_probes(
    context: &GpuContext,
    tracer: &GpuTracer,
    probes: &[Probe],
) -> GpuResult<Vec<[u32; 4]>> {
    let source = format!(
        "{TRACE_WGSL}\n{}",
        include_str!("../../shaders/probes.wgsl")
    )
    .replace("__STACK_CAPACITY__", &tracer.stack_capacity.to_string());
    let test_layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("probe IO"),
            entries: &[
                buffer_layout(
                    0,
                    wgpu::BufferBindingType::Storage { read_only: true },
                    wgpu::ShaderStages::COMPUTE,
                ),
                buffer_layout(
                    1,
                    wgpu::BufferBindingType::Storage { read_only: false },
                    wgpu::ShaderStages::COMPUTE,
                ),
            ],
        });
    let base_layout = tracer.pipeline.get_bind_group_layout(0);
    let pipeline = compute_pipeline(
        context,
        &source,
        "probe_main",
        &[Some(&base_layout), Some(&test_layout)],
        &[],
    )?;
    let inputs = storage(context, "probe inputs", probes)?;
    let bytes = probes.len() as u64 * 16;
    let output = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("probe answers"),
        size: bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let staging = context.staging("probe staging", bytes + 4)?;
    let group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("probe buffers"),
            layout: &test_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: inputs.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context.device.create_command_encoder(&Default::default());
    encoder.clear_buffer(&tracer.diagnostics, 0, None);
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &tracer.group, &[]);
        pass.set_bind_group(1, &group, &[]);
        pass.dispatch_workgroups((probes.len() as u32).div_ceil(8), 1, 1);
    }
    encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, bytes);
    encoder.copy_buffer_to_buffer(&tracer.diagnostics, 0, &staging, bytes, 4);
    let mut data = context.read::<u32>(&staging, context.queue.submit([encoder.finish()]))?;
    check_diagnostics(data.pop().unwrap())?;
    Ok(bytemuck::cast_slice(&data).to_vec())
}

fn settings() -> RenderSettings {
    RenderSettings {
        width: 37,
        height: 29,
        spp: 11,
        seed: 42,
        bounce_cap: 3,
        technique: Technique::NextEvent,
        view: View::Beauty,
        count_rays: false,
    }
}

fn check_floats(actual: [u32; 4], expected: [f32; 4], tolerance: f32) {
    for (channel, (actual, expected)) in actual.into_iter().zip(expected).enumerate() {
        let actual = f32::from_bits(actual);
        assert!(
            (actual - expected).abs() <= tolerance,
            "channel {channel}: {actual} vs {expected}"
        );
    }
}

#[test]
#[ignore = "requires a real compute adapter"]
fn metal_dispatch_rng_camera_hits_and_packed_records() -> GpuResult<()> {
    let context = pollster::block_on(GpuContext::request())?;
    context.verify_sentinel()?;
    let settings = settings();
    let (scene, camera) = cornell(settings.aspect())?;
    let config = GpuConfig::default();
    let tracer = GpuTracer::prepare(&context, &scene, &camera, settings, config)?;
    let flat = Bvh::build(scene.surfaces(), config.builder)?.flatten(scene.materials().len())?;
    let mut probes = Vec::new();
    let mut packed_answers = Vec::new();
    for slot in [0, 1] {
        let node: &[u32] = bytemuck::cast_slice(std::slice::from_ref(&flat.nodes()[slot]));
        let tri: &[u32] = bytemuck::cast_slice(std::slice::from_ref(&flat.triangles()[slot]));
        let mat = PackedMaterial::from(scene.materials()[slot]);
        for (kind, words) in [
            (4, node),
            (5, tri),
            (6, bytemuck::cast_slice(std::slice::from_ref(&mat))),
        ] {
            for (field, chunk) in words.chunks_exact(4).enumerate() {
                probes.push(Probe::field(kind, slot as u32, field as u32));
                packed_answers.push(chunk.try_into().unwrap());
            }
        }
    }
    let light = scene.light().unwrap();
    for (field, value) in [
        words(light.origin, light.area()),
        words(light.edge_u, 0.0),
        words(light.edge_v, 0.0),
        words(light.normal(), 0.0),
        words(light.radiance(), 0.0),
    ]
    .into_iter()
    .enumerate()
    {
        probes.push(Probe::field(8, 0, field as u32));
        packed_answers.push(value.map(f32::to_bits));
    }
    for (seed, pixel, sample) in [(42, 17, 3), (0, 0, 0), (u32::MAX, 42, 50)] {
        let mut probe = Probe::field(0, seed, pixel);
        probe.tags[3] = sample;
        let mut rng = SampleRng::new(seed, pixel, sample);
        probes.push(probe);
        packed_answers.push(std::array::from_fn(|_| rng.next_u32()));
    }

    let uv = [
        (0.113, 0.17),
        (0.23, 0.71),
        (0.52, 0.5),
        (0.81, 0.27),
        (0.93, 0.89),
        (0.0, 0.98),
    ];
    for (u, v) in uv {
        probes.push(Probe {
            a: [u, v, 0.0, 0.0],
            ..Probe::field(2, 0, 0)
        });
    }
    let mut hits = Vec::new();
    for (u, v) in uv {
        for upper in [3.0, f32::MAX] {
            let ray = camera.ray(u, v);
            probes.push(Probe::hit(ray, 0.0, upper));
            hits.push(scene.closest_hit_brute(ray, 0.0, upper));
        }
    }
    let actual = read_probes(&context, &tracer, &probes)?;
    assert_eq!(actual[..packed_answers.len()], packed_answers);
    let mut start = packed_answers.len();
    for (u, v) in uv {
        let ray = camera.ray(u, v);
        check_floats(actual[start], words(ray.direction, ray.origin.z), 1.0e-6);
        start += 1;
    }
    let mut hit_count = 0;
    for (found, want) in actual[start..].iter().zip(hits) {
        if let Some(want) = want {
            hit_count += 1;
            assert_eq!(found[0], want.primitive_id as u32);
            assert_eq!(
                found[2],
                scene.surfaces()[want.primitive_id].material as u32
            );
            assert!((f32::from_bits(found[1]) - want.geometry.t).abs() <= 1.0e-5);
            assert_eq!(found[3], 1);
        } else {
            assert_eq!(*found, [u32::MAX, 0, u32::MAX, 0]);
        }
    }
    assert!(hit_count > 0 && hit_count < actual.len() - start);
    println!(
        "{}: gradient 13×9/16×16, {} packed and RNG vectors, {} camera rays, {} hit/miss probes",
        context.adapter.name,
        packed_answers.len(),
        uv.len(),
        actual.len() - start
    );
    Ok(())
}

#[test]
#[ignore = "requires a real compute adapter"]
fn bounded_light_visibility_and_partial_batches() -> GpuResult<()> {
    let context = pollster::block_on(GpuContext::request())?;
    let settings = settings();
    let (_, camera) = cornell(settings.aspect())?;
    let light = QuadLight::new(
        Vec3::new(-0.5, 1.0, -0.5),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::splat(2.0),
    )?;
    let spheres = [
        (Vec3::new(0.0, 0.5, 0.0), 0.2),
        (Vec3::new(3.0, 0.25, 0.5), 0.17),
    ];
    let surfaces = spheres
        .iter()
        .map(|&(center, radius)| Surface {
            geometry: Geometry::Sphere(crate::geometry::Sphere::new(center, radius).unwrap()),
            material: 0,
        })
        .collect();
    let scene = Scene::new(
        vec![Material::Diffuse { albedo: Vec3::ONE }],
        surfaces,
        Some(light),
        Vec3::ZERO,
    )?;
    let tracer = GpuTracer::prepare(&context, &scene, &camera, settings, GpuConfig::default())?;
    let lighting = [
        Probe {
            a: [0.4, 0.0, 0.0, 0.9],
            b: [0.0, 1.0, 0.0, 0.5],
            ..Probe::field(3, 0, 0)
        },
        Probe {
            a: [0.0, 0.0, 0.0, 0.5],
            b: [0.0, 1.0, 0.0, 0.5],
            ..Probe::field(3, 0, 0)
        },
    ];
    let hit = Ray::new(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    let mut probes = lighting.to_vec();
    probes.push(Probe::hit(hit, 0.0, 0.299));
    probes.push(Probe::hit(hit, 0.0, 0.301));
    for slot in [0, 1] {
        probes.push(Probe::field(7, slot, 0));
        probes.push(Probe::field(7, slot, 1));
    }
    let answers = read_probes(&context, &tracer, &probes)?;
    let amount = 2.0 / std::f32::consts::PI;
    check_floats(
        answers[0],
        [amount, amount, amount, f32::from_bits(1)],
        1.0e-6,
    );
    assert_eq!(answers[0][3], 1);
    assert_eq!(answers[1], [0; 4]);
    assert_eq!(answers[2], [u32::MAX, 0, u32::MAX, 0]);
    assert_eq!(answers[3][0], 0);
    assert_eq!(answers[3][3], 1);
    for (slot, (center, radius)) in spheres.into_iter().enumerate() {
        assert_eq!(
            answers[4 + slot * 2],
            words(center, radius).map(f32::to_bits)
        );
        assert_eq!(answers[5 + slot * 2], [slot as u32, 0, 0, 0]);
    }
    let (scene, camera) = cornell(settings.aspect())?;
    let grouped = GpuTracer::prepare(&context, &scene, &camera, settings, GpuConfig::default())?;
    let scalar = GpuTracer::prepare(
        &context,
        &scene,
        &camera,
        settings,
        GpuConfig {
            samples_per_dispatch: 1,
            ..GpuConfig::default()
        },
    )?;
    let first = grouped.render_offline(&context)?;
    let repeat = grouped.render_offline(&context)?;
    let scalar = scalar.render_offline(&context)?;
    assert_eq!(first.dispatches, 3);
    assert_eq!(scalar.dispatches, 11);
    assert_eq!(first.frame.pixels(), repeat.frame.pixels());
    assert_eq!(first.frame.pixels(), scalar.frame.pixels());
    println!(
        "visible contribution {amount:.8}, occluded contribution 0, two sphere records, exact batch/reset parity"
    );
    Ok(())
}
