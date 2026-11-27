use wgpu::util::DeviceExt;

use super::{GpuContext, GpuResult};

impl GpuContext {
    /// Exercise pipeline compilation, padded dispatch and storage-to-staging readback.
    pub fn verify_sentinel(&self) -> GpuResult<()> {
        for (width, height) in [(13_u32, 9_u32), (16, 16)] {
            let count = width * height;
            // The extra record catches writes past the useful extent.
            let bytes = u64::from(count + 1) * 16;
            self.storage_limit("sentinel", bytes)?;
            let staging = self.staging("sentinel staging", bytes)?;
            let output = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sentinel output"),
                size: bytes,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let uniform = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("sentinel extent"),
                    contents: bytemuck::bytes_of(&[width, height, 0, 0]),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
            let shader = self
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("gradient sentinel"),
                    source: wgpu::ShaderSource::Wgsl(
                        include_str!("../../shaders/sentinel.wgsl").into(),
                    ),
                });
            self.check_failure()?;
            let pipeline = self
                .device
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("gradient sentinel"),
                    layout: None,
                    module: &shader,
                    entry_point: Some("gradient"),
                    compilation_options: Default::default(),
                    cache: None,
                });
            self.check_failure()?;
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("sentinel buffers"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: output.as_entire_binding(),
                    },
                ],
            });
            let mut encoder = self.device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
            }
            encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, Some(bytes));
            let submission = self.queue.submit([encoder.finish()]);
            let pixels = self.read::<[f32; 4]>(&staging, submission)?;
            for index in 0..count {
                let expected = [
                    (index % width) as f32,
                    (index / width) as f32,
                    index as f32,
                    1.0,
                ];
                if pixels[index as usize] != expected {
                    return Err(format!("sentinel mismatch at {index} for {width}×{height}").into());
                }
            }
            if pixels[count as usize] != [0.0; 4] {
                return Err(format!("sentinel wrote past {width}×{height} extent").into());
            }
        }
        Ok(())
    }
}
