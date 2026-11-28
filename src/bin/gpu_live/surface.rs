use std::sync::Arc;

use lumen::gpu::{GpuContext, GpuResult};
use winit::dpi::PhysicalSize;
use winit::window::Window;

pub struct Presentation {
    pub surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    size: PhysicalSize<u32>,
    configured: bool,
    uncapped: bool,
    capture: bool,
    recoveries: u8,
}

pub enum Frame {
    Ready(wgpu::SurfaceTexture),
    Retry(&'static str),
}

impl Presentation {
    pub fn new(
        surface: wgpu::Surface<'static>,
        context: &GpuContext,
        size: PhysicalSize<u32>,
        uncapped: bool,
        capture: bool,
    ) -> GpuResult<Self> {
        let caps = context.surface_capabilities(&surface);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .ok_or("adapter does not support the native surface")?;
        let present_mode = pick_mode(uncapped, &caps.present_modes);
        let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        if capture {
            if !caps.usages.contains(wgpu::TextureUsages::COPY_SRC)
                || !matches!(
                    format,
                    wgpu::TextureFormat::Bgra8UnormSrgb
                        | wgpu::TextureFormat::Rgba8UnormSrgb
                        | wgpu::TextureFormat::Bgra8Unorm
                        | wgpu::TextureFormat::Rgba8Unorm
                )
            {
                return Err("capture requires a copyable 8-bit RGB surface".into());
            }
            usage |= wgpu::TextureUsages::COPY_SRC;
        }
        let config = wgpu::SurfaceConfiguration {
            usage,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: size.width,
            height: size.height,
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode: *caps
                .alpha_modes
                .first()
                .ok_or("surface has no compositor alpha mode")?,
            view_formats: vec![],
        };
        let mut presentation = Self {
            surface,
            config,
            size,
            configured: false,
            uncapped,
            capture,
            recoveries: 0,
        };
        presentation.configure(context)?;
        Ok(presentation)
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.config.format
    }
    pub fn mode(&self) -> wgpu::PresentMode {
        self.config.present_mode
    }
    pub fn extent(&self) -> [u32; 2] {
        [self.size.width, self.size.height]
    }
    pub fn drawable(&self) -> bool {
        self.size.width != 0 && self.size.height != 0
    }

    pub fn resize(&mut self, context: &GpuContext, size: PhysicalSize<u32>) -> GpuResult<()> {
        if self.size != size {
            self.size = size;
            self.configured = false;
            self.configure(context)?;
        }
        Ok(())
    }

    fn configure(&mut self, context: &GpuContext) -> GpuResult<()> {
        if self.drawable() {
            let limit = context.device.limits().max_texture_dimension_2d;
            if self.size.width > limit || self.size.height > limit {
                return Err(format!(
                    "window {}×{} exceeds device surface limit {limit}",
                    self.size.width, self.size.height
                )
                .into());
            }
            self.config.width = self.size.width;
            self.config.height = self.size.height;
            self.surface.configure(&context.device, &self.config);
            context.check_failure()?;
            self.configured = true;
        }
        Ok(())
    }

    pub fn acquire(
        &mut self,
        instance: &wgpu::Instance,
        window: &Arc<Window>,
        context: &GpuContext,
    ) -> GpuResult<Frame> {
        use wgpu::CurrentSurfaceTexture::*;
        if !self.drawable() {
            return Ok(Frame::Retry("zero-size"));
        }
        if !self.configured {
            self.configure(context)?;
        }
        let reason = match self.surface.get_current_texture() {
            Success(texture) => {
                self.recoveries = 0;
                return Ok(Frame::Ready(texture));
            }
            Suboptimal(texture) => {
                self.recoveries = 0;
                self.configured = false;
                return Ok(Frame::Ready(texture));
            }
            Timeout => return Ok(Frame::Retry("timeout")),
            Occluded => return Ok(Frame::Retry("occluded")),
            Validation => {
                context.check_failure()?;
                return Err("wgpu rejected native surface acquisition".into());
            }
            Outdated => {
                self.configured = false;
                "outdated"
            }
            Lost => {
                self.recreate(instance, window, context)?;
                "lost"
            }
        };
        self.recoveries += 1;
        if self.recoveries >= 8 {
            return Err(format!("surface stayed {reason} after repeated recovery attempts").into());
        }
        Ok(Frame::Retry(reason))
    }

    pub fn recreate(
        &mut self,
        instance: &wgpu::Instance,
        window: &Arc<Window>,
        context: &GpuContext,
    ) -> GpuResult<()> {
        context.check_failure()?;
        let replacement = instance.create_surface(window.clone())?;
        let count = self.recoveries;
        *self = Self::new(
            replacement,
            context,
            window.inner_size(),
            self.uncapped,
            self.capture,
        )?;
        self.recoveries = count;
        Ok(())
    }
}

fn pick_mode(uncapped: bool, supported: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    use wgpu::PresentMode::*;
    if uncapped {
        for mode in [Immediate, Mailbox] {
            if supported.contains(&mode) {
                return mode;
            }
        }
    }
    Fifo
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chooses_only_supported_modes_with_explicit_fifo_fallback() {
        use wgpu::PresentMode::*;
        assert_eq!(pick_mode(false, &[Fifo, Immediate]), Fifo);
        assert_eq!(pick_mode(true, &[Fifo]), Fifo);
        assert_eq!(pick_mode(true, &[Fifo, Mailbox]), Mailbox);
        assert_eq!(pick_mode(true, &[Fifo, Mailbox, Immediate]), Immediate);
    }
}
