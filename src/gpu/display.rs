use wgpu::util::DeviceExt;

use crate::render_settings::View;

use super::{GpuContext, GpuResult};

/// Presents the tracer's linear sum and count at the source extent.
pub struct DisplayPass {
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    params: wgpu::Buffer,
}

impl DisplayPass {
    pub fn prepare(
        context: &GpuContext,
        source: &wgpu::Buffer,
        extent: [u32; 2],
        view: View,
        format: wgpu::TextureFormat,
    ) -> GpuResult<Self> {
        let [width, height] = extent;
        let pixels = width
            .checked_mul(height)
            .filter(|&n| n != 0)
            .ok_or("invalid display extent")?;
        let bytes = u64::from(pixels) * 16;
        context.storage_limit("display source", source.size())?;
        if source.size() < bytes {
            return Err("display buffer is smaller than the requested source extent".into());
        }
        let shader = context
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Lumen display shader"),
                source: wgpu::ShaderSource::Wgsl(include_str!("../../shaders/display.wgsl").into()),
            });
        context.check_failure()?;
        let manual = if format.is_srgb() { 0.0 } else { 1.0 };
        let pipeline = context
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Lumen display pipeline"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("present"),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[("MANUAL_SRGB", manual)],
                        ..Default::default()
                    },
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        context.check_failure()?;
        let params = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("display parameters"),
                contents: bytemuck::bytes_of(&[
                    width,
                    height,
                    u32::from(view.traces_lighting()),
                    1.0_f32.to_bits(),
                ]),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
        let group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("display buffers"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: source.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: params.as_entire_binding(),
                    },
                ],
            });
        context.check_failure()?;
        Ok(Self {
            pipeline,
            group,
            params,
        })
    }

    pub fn record(&self, encoder: &mut wgpu::CommandEncoder, surface: &wgpu::TextureView) {
        self.record_viewport(encoder, surface, None);
    }

    pub(super) fn update(&self, queue: &wgpu::Queue, view: View, exposure: f32) {
        let data = [u32::from(view.traces_lighting()), exposure.to_bits()];
        queue.write_buffer(&self.params, 8, bytemuck::bytes_of(&data));
    }

    pub(super) fn record_viewport(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        surface: &wgpu::TextureView,
        viewport: Option<[f32; 4]>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Lumen display"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: surface,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        if let Some([x, y, width, height]) = viewport {
            pass.set_viewport(x, y, width, height, 0.0, 1.0);
        }
        pass.draw(0..3, 0..1);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::gpu::tracer::storage;
    use crate::integrator::Technique;
    use crate::math::Vec3;
    use crate::render::{Frame, ImageFormat, RenderSettings};

    #[test]
    #[ignore = "requires a real graphics adapter"]
    fn display_patches_match_cpu_png_with_both_srgb_paths() -> GpuResult<()> {
        let context = pollster::block_on(GpuContext::request())?;
        let rgb = [
            Vec3::ZERO,
            Vec3::new(0.002, 0.003_15, 0.006),
            Vec3::new(0.05, 0.18, 0.5),
            Vec3::new(1.0, 2.0, 8.0),
            Vec3::new(0.5, 0.17, 0.9),
            Vec3::new(0.04, 22.0, 0.7),
        ];
        let width = rgb.len() as u32;
        let sums = rgb.map(|p| [p.x * 2.0, p.y * 2.0, p.z * 2.0, 2.0]);
        let source = storage(&context, "display test patches", &sums)?;
        for view in [View::Beauty, View::Normals] {
            let settings = RenderSettings {
                width,
                height: 1,
                spp: 2,
                seed: 42,
                bounce_cap: 3,
                technique: Technique::NextEvent,
                view,
                count_rays: false,
            };
            let frame = Frame::from_linear(settings, rgb.to_vec())?;
            let temp = std::env::temp_dir()
                .join(format!("lumen-display-patches-{}.png", std::process::id()));
            frame.write(&temp, ImageFormat::Png)?;
            let expected = image::open(&temp)?.to_rgb8();
            std::fs::remove_file(&temp)?;

            for format in [
                wgpu::TextureFormat::Rgba8Unorm,
                wgpu::TextureFormat::Rgba8UnormSrgb,
            ] {
                let pass = DisplayPass::prepare(&context, &source, [width, 1], view, format)?;
                let size = wgpu::Extent3d {
                    width,
                    height: 1,
                    depth_or_array_layers: 1,
                };
                let target = context.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("display patches target"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let target_view = target.create_view(&Default::default());
                let row = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
                let staging = context.staging("display patches staging", u64::from(row))?;
                let mut encoder = context.device.create_command_encoder(&Default::default());
                pass.record(&mut encoder, &target_view);
                encoder.copy_texture_to_buffer(
                    target.as_image_copy(),
                    wgpu::TexelCopyBufferInfo {
                        buffer: &staging,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(row),
                            rows_per_image: Some(1),
                        },
                    },
                    size,
                );
                let data =
                    context.read::<u8>(&staging, context.queue.submit([encoder.finish()]))?;
                for (actual, expected) in data.chunks_exact(4).zip(expected.pixels()) {
                    assert_eq!(actual[3], 255);
                    for (&a, e) in actual.iter().zip(expected.0) {
                        assert!(
                            a.abs_diff(e) <= 1,
                            "{format:?}/{view:?}: Metal {a}, PNG {e}"
                        );
                    }
                }
            }
        }
        println!("6 patches, two views, manual and attachment sRGB within one byte of decoded PNG");
        Ok(())
    }
}
