#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

use bytemuck::Pod;
use wgpu::util::DeviceExt;

use crate::bvh::{BuildMethod, Bvh, STACK_CAPACITY};
use crate::camera::Camera;
use crate::math::Vec3;
#[cfg(not(target_arch = "wasm32"))]
use crate::render::Frame;
use crate::render_settings::RenderSettings;
use crate::scene::Scene;

use super::abi::{PackedMaterial, Params, pack_spheres};
use super::{GpuContext, GpuResult};

pub(super) const TRACE_WGSL: &str = concat!(
    include_str!("../../shaders/scene.wgsl"),
    "\n",
    include_str!("../../shaders/trace.wgsl"),
);
const ACCUMULATE_WGSL: &str = include_str!("../../shaders/accumulate.wgsl");
const PIXEL_STRIDE: u64 = 16;
const DIAGNOSTIC_BYTES: u64 = 4;
#[cfg(not(target_arch = "wasm32"))]
const TIMESTAMP_BYTES: u64 = 16;
const MAX_EXACT_COUNT: u32 = 1 << 24;
#[cfg(not(target_arch = "wasm32"))]
const PASSES_PER_SUBMISSION: u32 = 4;

#[derive(Clone, Copy, Debug)]
pub struct GpuConfig {
    pub workgroup_size: u32,
    pub samples_per_dispatch: u32,
    pub builder: BuildMethod,
}

impl Default for GpuConfig {
    fn default() -> Self {
        Self {
            workgroup_size: 8,
            samples_per_dispatch: 4,
            builder: BuildMethod::Sah,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub struct OfflineResult {
    pub frame: Frame,
    /// First batch encoding through mapped readback, including the host copy.
    pub render_time: Duration,
    pub gpu_time: Option<Duration>,
    pub staging_setup_time: Duration,
    pub decode_time: Duration,
    pub dispatches: u32,
}

pub struct GpuTracer {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    group: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
    scene_buffers: [wgpu::Buffer; 4],
    params: Params,
    accumulation: wgpu::Buffer,
    diagnostics: wgpu::Buffer,
    settings: RenderSettings,
    config: GpuConfig,
    groups: [u32; 2],
    target_spp: u32,
    stack_capacity: usize,
    buffer_bytes: [(&'static str, u64); 7],
}

impl GpuTracer {
    pub fn prepare(
        context: &GpuContext,
        scene: &Scene,
        camera: &Camera,
        settings: RenderSettings,
        config: GpuConfig,
    ) -> GpuResult<Self> {
        let pixel_count = settings.pixels()?;
        let groups = validate_dispatch(context.device.limits(), settings, config)?;
        let target_spp = target_spp(settings);
        if target_spp > MAX_EXACT_COUNT || settings.bounce_cap == u32::MAX || settings.count_rays {
            return Err(
                "unsupported GPU sample count, bounce cap or CPU ray instrumentation".into(),
            );
        }
        let limits = context.device.limits();
        if size_of::<Params>() as u64 > limits.max_uniform_buffer_binding_size
            || limits.max_uniform_buffers_per_shader_stage < 1
            || limits.max_storage_buffers_per_shader_stage < 6
        {
            return Err("adapter limits are too small for Lumen's shader bindings".into());
        }
        let image_bytes = pixel_count as u64 * PIXEL_STRIDE;
        context.storage_limit("linear accumulation", image_bytes)?;
        let surfaces = if scene.runtime_light {
            &scene.surfaces()[..scene.first_light_id]
        } else {
            scene.surfaces()
        };
        let tree = Bvh::build(surfaces, config.builder)?;
        let flat = tree.flatten(scene.materials().len())?;
        flat.validate_buffer_limits(
            limits.max_storage_buffer_binding_size,
            limits.max_buffer_size,
        )?;
        let stack_capacity = stack_capacity(flat.stack_bound())?;

        let materials: Vec<_> = scene
            .materials()
            .iter()
            .copied()
            .map(PackedMaterial::from)
            .collect();
        let spheres = pack_spheres(scene, &flat)?;
        let counts = [
            flat.nodes().len(),
            flat.triangles().len(),
            materials.len(),
            spheres.len(),
        ];
        let counts = counts.map(|count| count as u32);
        let params = Params::new(
            scene,
            camera,
            settings,
            [target_spp, config.samples_per_dispatch],
            counts,
        );
        let uniforms = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("tracer parameters"),
                contents: bytemuck::bytes_of(&params),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
        let nodes = storage(context, "BVH nodes", flat.nodes())?;
        let triangles = storage(context, "packed triangles", flat.triangles())?;
        let materials = storage(context, "materials", &materials)?;
        let spheres = storage(context, "direct spheres", &spheres)?;
        let accumulation = output_buffer(context, "linear accumulation", image_bytes);
        let diagnostics = output_buffer(context, "shader diagnostics", DIAGNOSTIC_BYTES);
        let buffers = [
            &uniforms,
            &nodes,
            &triangles,
            &materials,
            &spheres,
            &accumulation,
            &diagnostics,
        ];
        let labels = [
            "uniform",
            "nodes",
            "triangles",
            "materials",
            "spheres",
            "accumulation",
            "diagnostics",
        ];
        let buffer_bytes = std::array::from_fn(|i| (labels[i], buffers[i].size()));
        let layout = scene_layout(context);
        let group = bind_tracer(context, &layout, buffers);
        let source = format!("{TRACE_WGSL}\n{ACCUMULATE_WGSL}")
            .replace("__STACK_CAPACITY__", &stack_capacity.to_string());
        let pipeline = compute_pipeline(
            context,
            &source,
            "accumulate",
            &[Some(&layout)],
            &[("GROUP_SIZE", f64::from(config.workgroup_size))],
        )?;
        Ok(Self {
            pipeline,
            layout,
            group,
            uniforms,
            scene_buffers: [nodes, triangles, materials, spheres],
            params,
            accumulation,
            diagnostics,
            settings,
            config,
            groups,
            target_spp,
            stack_capacity,
            buffer_bytes,
        })
    }

    pub fn buffer_bytes(&self) -> &[(&'static str, u64)] {
        &self.buffer_bytes
    }

    pub fn stack_capacity(&self) -> usize {
        self.stack_capacity
    }

    pub fn accumulation(&self) -> &wgpu::Buffer {
        &self.accumulation
    }

    pub(super) fn set_light_position(&mut self, position: Vec3) -> GpuResult<bool> {
        Ok(self.params.set_light_position(position)?)
    }

    pub(super) fn triangle_count(&self) -> u32 {
        self.params.triangle_count()
    }

    pub(super) fn update_frame(
        &mut self,
        context: &GpuContext,
        camera: &Camera,
        settings: RenderSettings,
    ) -> GpuResult<()> {
        let extent_changed =
            (self.settings.width, self.settings.height) != (settings.width, settings.height);
        if extent_changed {
            let bytes = settings.pixels()? as u64 * PIXEL_STRIDE;
            let groups = validate_dispatch(context.device.limits(), settings, self.config)?;
            context.storage_limit("linear accumulation", bytes)?;
            let buffer = output_buffer(context, "linear accumulation", bytes);
            let [nodes, triangles, materials, spheres] = &self.scene_buffers;
            let group = bind_tracer(
                context,
                &self.layout,
                [
                    &self.uniforms,
                    nodes,
                    triangles,
                    materials,
                    spheres,
                    &buffer,
                    &self.diagnostics,
                ],
            );
            context.check_failure()?;
            self.group = group;
            self.accumulation = buffer;
            self.groups = groups;
            self.buffer_bytes[5].1 = bytes;
        }
        self.target_spp = target_spp(settings);
        self.settings = settings;
        self.params.update_frame(camera, settings, self.target_spp);
        context
            .queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&self.params));
        Ok(())
    }

    pub fn record_sample_pass(&self, encoder: &mut wgpu::CommandEncoder) {
        self.record_pass(encoder, None);
    }

    pub(super) fn record_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        timestamp_writes: Option<wgpu::ComputePassTimestampWrites<'_>>,
    ) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Lumen sample dispatch"),
            timestamp_writes,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.dispatch_workgroups(self.groups[0], self.groups[1], 1);
    }

    pub fn record_reset(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.clear_buffer(&self.accumulation, 0, None);
        encoder.clear_buffer(&self.diagnostics, 0, None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn render_offline(&self, context: &GpuContext) -> GpuResult<OfflineResult> {
        let setup = Instant::now();
        let image_bytes = self.accumulation.size();
        let timing = if context
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            let query = context.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("sample pass endpoints"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            });
            let resolve = context.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("timestamp resolve"),
                size: TIMESTAMP_BYTES,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            Some((query, resolve))
        } else {
            None
        };
        let timestamp_bytes = if timing.is_some() { TIMESTAMP_BYTES } else { 0 };
        let diagnostics_offset = image_bytes + timestamp_bytes;
        let staging = context.staging("offline staging", diagnostics_offset + DIAGNOSTIC_BYTES)?;
        let dispatches = self.target_spp.div_ceil(self.config.samples_per_dispatch);
        let staging_setup_time = setup.elapsed();
        let start = Instant::now();
        // One pass per update makes storage hazards explicit on each backend.
        // Submit several passes together, then map only the final copy.
        let mut completed = 0;
        let latest = loop {
            let count = (dispatches - completed).min(PASSES_PER_SUBMISSION);
            let mut encoder = context.device.create_command_encoder(&Default::default());
            if completed == 0 {
                self.record_reset(&mut encoder);
            }
            for index in completed..completed + count {
                let timestamps = timing.as_ref().and_then(|(query, _)| {
                    (index == 0 || index + 1 == dispatches).then_some(
                        wgpu::ComputePassTimestampWrites {
                            query_set: query,
                            beginning_of_pass_write_index: (index == 0).then_some(0),
                            end_of_pass_write_index: (index + 1 == dispatches).then_some(1),
                        },
                    )
                });
                self.record_pass(&mut encoder, timestamps);
            }
            completed += count;
            if completed == dispatches {
                encoder.copy_buffer_to_buffer(&self.accumulation, 0, &staging, 0, image_bytes);
                if let Some((query, resolve)) = &timing {
                    encoder.resolve_query_set(query, 0..2, resolve, 0);
                    encoder.copy_buffer_to_buffer(
                        resolve,
                        0,
                        &staging,
                        image_bytes,
                        timestamp_bytes,
                    );
                }
                encoder.copy_buffer_to_buffer(
                    &self.diagnostics,
                    0,
                    &staging,
                    diagnostics_offset,
                    DIAGNOSTIC_BYTES,
                );
                break context.queue.submit([encoder.finish()]);
            }
            context.queue.submit([encoder.finish()]);
        };
        let mut words = context.read::<u32>(&staging, latest)?;
        let render_time = start.elapsed();
        let decode = Instant::now();
        check_diagnostics(words.pop().ok_or("empty GPU readback")?)?;
        let gpu_time = if timing.is_some() {
            let values = words.split_off(words.len() - 4);
            let first = u64::from(values[0]) | (u64::from(values[1]) << 32);
            let last = u64::from(values[2]) | (u64::from(values[3]) << 32);
            last.checked_sub(first)
                .filter(|&ticks| ticks != 0)
                .map(|ticks| {
                    Duration::from_secs_f64(
                        ticks as f64 * f64::from(context.queue.get_timestamp_period()) * 1.0e-9,
                    )
                })
        } else {
            None
        };
        let pixels = words
            .chunks_exact(4)
            .enumerate()
            .map(|(index, raw)| {
                let [x, y, z, count] = [raw[0], raw[1], raw[2], raw[3]].map(f32::from_bits);
                if count != self.target_spp as f32 {
                    return Err(format!(
                        "GPU pixel {index}: expected {} samples, read {count}",
                        self.target_spp
                    ));
                }
                Ok(Vec3::new(x, y, z) * count.recip())
            })
            .collect::<Result<Vec<_>, _>>()?;
        let frame = Frame::from_linear(self.settings, pixels)?;
        Ok(OfflineResult {
            frame,
            render_time,
            gpu_time,
            staging_setup_time,
            decode_time: decode.elapsed(),
            dispatches,
        })
    }
}

fn target_spp(settings: RenderSettings) -> u32 {
    if settings.view.traces_lighting() {
        settings.spp
    } else {
        1
    }
}

fn output_buffer(context: &GpuContext, label: &str, size: u64) -> wgpu::Buffer {
    context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

fn bind_tracer(
    context: &GpuContext,
    layout: &wgpu::BindGroupLayout,
    buffers: [&wgpu::Buffer; 7],
) -> wgpu::BindGroup {
    context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tracing buffers"),
            layout,
            entries: &std::array::from_fn::<_, 7, _>(|index| wgpu::BindGroupEntry {
                binding: index as u32,
                resource: buffers[index].as_entire_binding(),
            }),
        })
}

fn validate_dispatch(
    limits: wgpu::Limits,
    settings: RenderSettings,
    config: GpuConfig,
) -> GpuResult<[u32; 2]> {
    let size = config.workgroup_size;
    if !matches!(size, 8 | 16)
        || config.samples_per_dispatch == 0
        || config.samples_per_dispatch > 64
    {
        return Err(
            "GPU workgroup must be 8 or 16 and dispatch samples must be between 1 and 64".into(),
        );
    }
    if size > limits.max_compute_workgroup_size_x
        || size > limits.max_compute_workgroup_size_y
        || size * size > limits.max_compute_invocations_per_workgroup
    {
        return Err(format!("device does not support {size}×{size} compute workgroups").into());
    }
    let groups = [
        settings.width.div_ceil(size),
        settings.height.div_ceil(size),
    ];
    if groups
        .into_iter()
        .any(|count| count > limits.max_compute_workgroups_per_dimension)
    {
        return Err("render extent exceeds device compute dispatch limits".into());
    }
    Ok(groups)
}

fn stack_capacity(bound: usize) -> GpuResult<usize> {
    if bound > STACK_CAPACITY {
        return Err(format!("packed BVH requires {bound} stack entries").into());
    }
    // Specializing small scenes reduces per-invocation scratch storage.
    Ok(bound.max(8).next_power_of_two())
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn check_diagnostics(flags: u32) -> GpuResult<()> {
    if flags != 0 {
        return Err(
            format!("GPU diagnostic flags 0x{flags:02x} (1=index, 2=stack, 4=non-finite)").into(),
        );
    }
    Ok(())
}

pub(super) fn storage<T: Pod>(
    context: &GpuContext,
    label: &str,
    records: &[T],
) -> GpuResult<wgpu::Buffer> {
    // Runtime arrays still need a bindable allocation when the logical count is zero.
    let dummy = T::zeroed();
    let bytes = if records.is_empty() {
        bytemuck::bytes_of(&dummy)
    } else {
        bytemuck::cast_slice(records)
    };
    context.storage_limit(label, bytes.len() as u64)?;
    Ok(context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytes,
            usage: wgpu::BufferUsages::STORAGE,
        }))
}

pub(super) fn buffer_layout(
    binding: u32,
    ty: wgpu::BufferBindingType,
    visibility: wgpu::ShaderStages,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn scene_layout(context: &GpuContext) -> wgpu::BindGroupLayout {
    let entries = std::array::from_fn::<_, 7, _>(|i| {
        let ty = if i == 0 {
            wgpu::BufferBindingType::Uniform
        } else {
            wgpu::BufferBindingType::Storage { read_only: i < 5 }
        };
        buffer_layout(i as u32, ty, wgpu::ShaderStages::COMPUTE)
    });
    context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shared tracer layout"),
            entries: &entries,
        })
}

pub(super) fn compute_pipeline(
    context: &GpuContext,
    source: &str,
    entry: &str,
    groups: &[Option<&wgpu::BindGroupLayout>],
    constants: &[(&str, f64)],
) -> GpuResult<wgpu::ComputePipeline> {
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(entry),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
    context.check_failure()?;
    let layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(entry),
            bind_group_layouts: groups,
            immediate_size: 0,
        });
    let pipeline = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: Some(&layout),
            module: &module,
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants,
                ..Default::default()
            },
            cache: None,
        });
    context.check_failure()?;
    Ok(pipeline)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "probes.rs"]
mod probes;
