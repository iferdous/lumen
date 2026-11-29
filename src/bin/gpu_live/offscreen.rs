use super::{
    Args, Benchmark, COMPLETION_RETRY, FrameQueue, GpuConfig, GpuContext, GpuResult, LiveRenderer,
    MAX_FRAMES_IN_FLIGHT, Pose, RenderSettings, Technique, View,
};
use serde_json::json;
use std::time::Instant;

pub(super) fn run(args: Args) -> GpuResult<()> {
    let extent = [args.width, args.height];
    let (scene, camera) = args.scene.load(&args.obj, extent)?;
    let context = pollster::block_on(GpuContext::request())?;
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let settings = RenderSettings {
        width: args.width,
        height: args.height,
        spp: args.cap,
        seed: args.seed,
        bounce_cap: args.bounces,
        technique: Technique::NextEvent,
        view: View::Beauty,
        count_rays: false,
    };
    let config = GpuConfig {
        workgroup_size: args.workgroup,
        ..Default::default()
    };
    let mut renderer = LiveRenderer::prepare(&context, &scene, camera, settings, config, format)?;
    let texture = context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Offscreen benchmark film"),
        size: wgpu::Extent3d {
            width: args.width,
            height: args.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let target = texture.create_view(&Default::default());
    let mut benchmark = Benchmark::new(
        args.benchmark
            .ok_or("offscreen mode requires a benchmark path")?,
        args.seconds,
        args.warmup,
        args.scene.camera_path(),
        &context,
    )?;
    let start = Pose::from_camera(camera);
    let mut queue = FrameQueue::new();
    while !benchmark.complete(Instant::now()) {
        if queue.pending(&context)? >= MAX_FRAMES_IN_FLIGHT {
            std::thread::sleep(COMPLETION_RETRY);
            continue;
        }
        let now = Instant::now();
        let pose = benchmark.path_time(now);
        renderer.set_camera(benchmark.path.pose(start, pose).camera(extent)?);
        renderer.invalidate();
        let slot = benchmark.reserve(&context, now)?;
        let timestamps = slot.map(|index| benchmark.timestamps(index));
        let mut encoder = context.device.create_command_encoder(&Default::default());
        renderer.record_sample(&context, &mut encoder, timestamps)?;
        if renderer.samples() != 1 {
            return Err("offscreen benchmark requires one sample per submitted frame".into());
        }
        renderer.record_display(&mut encoder, &target, extent);
        if let Some(index) = slot {
            benchmark.resolve(index, &mut encoder);
        }
        context.queue.submit([encoder.finish()]);
        benchmark.record_frame(Instant::now(), now, slot, None);
        queue.track(&context.queue);
    }
    while queue.pending(&context)? > 0 {
        std::thread::sleep(COMPLETION_RETRY);
    }
    benchmark.finish(
        &context,
        json!({
            "scene": args.scene.key(),
            "packed_triangles": renderer.triangle_count(),
            "internal_extent": extent,
            "target_extent": extent,
            "target_format": format!("{format:?}"),
            "timing_boundary": "queue-submit-offscreen",
            "max_frames_in_flight": MAX_FRAMES_IN_FLIGHT,
            "adapter": context.adapter.name,
            "backend": format!("{:?}", context.adapter.backend),
            "seed": args.seed,
            "bounce_cap": args.bounces,
            "integrator": "nee",
            "spp_per_moving_frame": 1,
            "workgroup_size": args.workgroup,
            "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        }),
    )
}
