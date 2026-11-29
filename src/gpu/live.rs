use crate::camera::Camera;
use crate::integrator::Technique;
use crate::math::{Ray, Vec3};
use crate::render_settings::{RenderSettings, View};
use crate::scene::Scene;

use super::{DisplayPass, GpuConfig, GpuContext, GpuResult, GpuTracer};

/// Presentation-independent progressive renderer. Record and submit frames in order on one queue.
pub struct LiveRenderer {
    tracer: GpuTracer,
    display: DisplayPass,
    camera: Camera,
    settings: RenderSettings,
    config: GpuConfig,
    format: wgpu::TextureFormat,
    exposure: f32,
    history: History,
}

#[derive(Default)]
struct History {
    dirty: bool,
    generation: u32,
    samples: u32,
}

impl History {
    fn invalidate(&mut self) {
        if !self.dirty {
            self.generation = self.generation.wrapping_add(1);
            self.dirty = true;
        }
    }
}

impl LiveRenderer {
    pub fn prepare(
        context: &GpuContext,
        scene: &Scene,
        camera: Camera,
        settings: RenderSettings,
        mut config: GpuConfig,
        format: wgpu::TextureFormat,
    ) -> GpuResult<Self> {
        if settings.spp == 0 || settings.spp > (1 << 24) {
            return Err("live sample cap must be between 1 and 16,777,216".into());
        }
        config.samples_per_dispatch = 1;
        let tracer = GpuTracer::prepare(context, scene, &camera, settings, config)?;
        let display = DisplayPass::prepare(
            context,
            tracer.accumulation(),
            [settings.width, settings.height],
            settings.view,
            format,
        )?;
        Ok(Self {
            tracer,
            display,
            camera,
            settings,
            config,
            format,
            exposure: 1.0,
            history: History {
                dirty: true,
                ..Default::default()
            },
        })
    }

    pub fn extent(&self) -> [u32; 2] {
        [self.settings.width, self.settings.height]
    }

    pub fn samples(&self) -> u32 {
        if self.history.dirty {
            0
        } else {
            self.history.samples
        }
    }

    pub fn needs_sample(&self) -> bool {
        let cap = if self.settings.view.traces_lighting() {
            self.settings.spp
        } else {
            1
        };
        self.samples() < cap
    }

    pub fn invalidate(&mut self) {
        self.history.invalidate();
    }

    /// Stage the new origin with the frame uniform and invalidate the shared radiance history.
    pub fn set_light_position(&mut self, position: Vec3) -> GpuResult<bool> {
        let changed = self.tracer.set_light_position(position)?;
        if changed {
            self.invalidate();
        }
        Ok(changed)
    }

    pub fn triangle_count(&self) -> u32 {
        self.tracer.triangle_count()
    }

    /// Cast through the displayed film. A captured drag may continue past its edges.
    pub fn pointer_ray(
        &self,
        surface_extent: [u32; 2],
        point: [f32; 2],
        captured: bool,
    ) -> Option<Ray> {
        if surface_extent.contains(&0) || !point.into_iter().all(f32::is_finite) {
            return None;
        }
        let [x, y, width, height] = fit(self.extent(), surface_extent);
        let u = (point[0] - x) / width;
        let v = (point[1] - y) / height;
        if !captured && (!(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v)) {
            return None;
        }
        Some(self.camera.ray(u, v))
    }
    pub fn set_camera(&mut self, camera: Camera) {
        if self.camera != camera {
            self.camera = camera;
            self.invalidate();
        }
    }

    pub fn set_view(&mut self, view: View, technique: Technique) {
        if self.settings.view != view || self.settings.technique != technique {
            self.settings.view = view;
            self.settings.technique = technique;
            self.invalidate();
        }
    }

    pub fn set_exposure(&mut self, context: &GpuContext, exposure: f32) -> GpuResult<()> {
        if !exposure.is_finite() || !(0.015625..=64.0).contains(&exposure) {
            return Err("exposure must be between 1/64 and 64".into());
        }
        self.exposure = exposure;
        self.display
            .update(&context.queue, self.settings.view, exposure);
        Ok(())
    }

    pub fn set_format(
        &mut self,
        context: &GpuContext,
        format: wgpu::TextureFormat,
    ) -> GpuResult<()> {
        if format != self.format {
            self.display = DisplayPass::prepare(
                context,
                self.tracer.accumulation(),
                self.extent(),
                self.settings.view,
                format,
            )?;
            self.display
                .update(&context.queue, self.settings.view, self.exposure);
            self.format = format;
        }
        Ok(())
    }

    /// Update projection and target together while retaining the uploaded scene.
    pub fn resize(
        &mut self,
        context: &GpuContext,
        extent: [u32; 2],
        camera: Camera,
    ) -> GpuResult<()> {
        if self.extent() == extent {
            self.set_camera(camera);
            return Ok(());
        }
        let [width, height] = extent;
        let settings = RenderSettings {
            width,
            height,
            ..self.settings
        };
        self.tracer.update_frame(context, &camera, settings)?;
        self.display = DisplayPass::prepare(
            context,
            self.tracer.accumulation(),
            extent,
            settings.view,
            self.format,
        )?;
        self.settings = settings;
        self.camera = camera;
        self.invalidate();
        Ok(())
    }

    /// Replace the resident scene and invalidate the shared history.
    pub fn replace_scene(
        &mut self,
        context: &GpuContext,
        scene: &Scene,
        camera: Camera,
    ) -> GpuResult<()> {
        let tracer = GpuTracer::prepare(context, scene, &camera, self.settings, self.config)?;
        let display = DisplayPass::prepare(
            context,
            tracer.accumulation(),
            self.extent(),
            self.settings.view,
            self.format,
        )?;
        self.tracer = tracer;
        self.display = display;
        self.camera = camera;
        self.invalidate();
        Ok(())
    }

    pub fn record_sample(
        &mut self,
        context: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        timestamps: Option<wgpu::ComputePassTimestampWrites<'_>>,
    ) -> GpuResult<()> {
        if self.history.dirty {
            let settings = RenderSettings {
                seed: self.settings.seed.wrapping_add(self.history.generation),
                ..self.settings
            };
            self.tracer.update_frame(context, &self.camera, settings)?;
            self.display
                .update(&context.queue, settings.view, self.exposure);
            self.tracer.record_reset(encoder);
            self.history.samples = 0;
            self.history.dirty = false;
        }
        if self.needs_sample() {
            self.tracer.record_pass(encoder, timestamps);
            self.history.samples += 1;
        }
        Ok(())
    }

    pub fn record_display(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        surface_extent: [u32; 2],
    ) {
        self.display
            .record_viewport(encoder, target, Some(fit(self.extent(), surface_extent)));
    }
}

fn fit(source: [u32; 2], surface: [u32; 2]) -> [f32; 4] {
    let [width, height] = surface.map(|n| n as f32);
    let [w, h] = source.map(|n| n as f32);
    let scale = (width / w).min(height / h);
    let [w, h] = [(w * scale).min(width), (h * scale).min(height)];
    [(width - w) * 0.5, (height - h) * 0.5, w, h]
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scene::{QuadLight, cornell, cornell_playground};

    #[test]
    fn fit_centers_without_stretching_at_retina_and_widescreen_extents() {
        assert_eq!(fit([800, 600], [1600, 1200]), [0.0, 0.0, 1600.0, 1200.0]);
        assert_eq!(fit([800, 600], [1920, 1080]), [240.0, 0.0, 1440.0, 1080.0]);
    }

    #[test]
    fn invalidations_coalesce_and_advance_the_stream_once_per_new_history() {
        let mut history = History::default();
        history.invalidate();
        history.invalidate();
        assert_eq!(history.generation, 1);
        history.dirty = false;
        history.invalidate();
        assert_eq!(history.generation, 2);
    }

    fn trace_and_read(
        context: &GpuContext,
        renderer: &mut LiveRenderer,
        samples: u32,
    ) -> GpuResult<Vec<[f32; 4]>> {
        let staging = context.staging("live probe", renderer.tracer.accumulation().size())?;
        let mut encoder = context.device.create_command_encoder(&Default::default());
        renderer.record_sample(context, &mut encoder, None)?;
        encoder.copy_buffer_to_buffer(
            renderer.tracer.accumulation(),
            0,
            &staging,
            0,
            staging.size(),
        );
        let data = context.read::<[f32; 4]>(&staging, context.queue.submit([encoder.finish()]))?;
        assert_eq!(renderer.samples(), samples);
        assert!(
            data.iter()
                .all(|pixel| pixel[3] == samples as f32 && pixel.iter().all(|v| v.is_finite()))
        );
        Ok(data)
    }

    fn emitter_pixel(camera: Camera, light: QuadLight, [width, height]: [u32; 2]) -> usize {
        let relative = light.sample(0.5, 0.5) - camera.origin;
        let depth = relative.dot(camera.forward);
        let x = relative.dot(camera.horizontal) / (depth * camera.horizontal.length_squared());
        let y = relative.dot(camera.vertical) / (depth * camera.vertical.length_squared());
        let column = ((0.5 + 0.5 * x) * width as f32) as usize;
        let row = ((0.5 - 0.5 * y) * height as f32) as usize;
        row * width as usize + column
    }

    #[test]
    #[ignore = "requires a real compute and graphics adapter"]
    fn runtime_light_updates_hits_and_sampling_without_replacing_the_scene() -> GpuResult<()> {
        let context = pollster::block_on(GpuContext::request())?;
        let mut settings = RenderSettings {
            width: 80,
            height: 60,
            spp: 2,
            seed: 42,
            bounce_cap: 3,
            technique: Technique::NextEvent,
            view: View::Beauty,
            count_rays: false,
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let config = GpuConfig::default();
        let (scene, camera) = cornell_playground(settings.aspect())?;
        let mut live = LiveRenderer::prepare(&context, &scene, camera, settings, config, format)?;
        assert_eq!(live.triangle_count() as usize, scene.surfaces().len() - 2);
        let emitter = scene.light().unwrap();
        let original_pixel = emitter_pixel(camera, emitter, live.extent());
        assert_eq!(
            trace_and_read(&context, &mut live, 1)?[original_pixel][..3],
            [15.0; 3]
        );
        let before = trace_and_read(&context, &mut live, 2)?;
        assert!(!live.set_light_position(emitter.origin)?);
        assert_eq!(live.samples(), 2);
        let position = emitter.origin + Vec3::new(0.64, 0.0, -0.12);
        let moved = QuadLight::new(position, emitter.edge_u, emitter.edge_v, emitter.radiance())?;
        assert!(live.set_light_position(position)?);
        assert_eq!(live.samples(), 0);
        let first = trace_and_read(&context, &mut live, 1)?;
        let moved_pixel = emitter_pixel(camera, moved, live.extent());
        assert_eq!(first[moved_pixel][..3], [15.0; 3]);
        assert!(
            first[original_pixel][..3]
                .iter()
                .all(|&channel| channel < 15.0)
        );
        let after = trace_and_read(&context, &mut live, 2)?;
        assert_ne!(before, after);
        assert_eq!(live.triangle_count() as usize, scene.surfaces().len() - 2);

        // Replay the independently built destination using the same history seed.
        settings.seed = settings.seed.wrapping_add(live.history.generation);
        let restored = scene.with_light(Some(moved))?;
        let mut replay =
            LiveRenderer::prepare(&context, &restored, camera, settings, config, format)?;
        assert_eq!(first, trace_and_read(&context, &mut replay, 1)?);
        assert_eq!(after, trace_and_read(&context, &mut replay, 2)?);

        // The legacy two-triangle light gives the same unjittered geometric normals.
        let old = cornell(settings.aspect())?.0.with_light(Some(moved))?;
        settings.view = View::Normals;
        live.set_view(settings.view, settings.technique);
        let mut legacy = LiveRenderer::prepare(&context, &old, camera, settings, config, format)?;
        assert_eq!(
            trace_and_read(&context, &mut live, 1)?,
            trace_and_read(&context, &mut legacy, 1)?
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires a real compute and graphics adapter"]
    fn live_history_restarts_on_gpu_and_resumes_from_one_sample() -> GpuResult<()> {
        let context = pollster::block_on(GpuContext::request())?;
        let mut settings = RenderSettings {
            width: 71,
            height: 51,
            spp: 3,
            seed: 42,
            bounce_cap: 3,
            technique: Technique::NextEvent,
            view: View::Beauty,
            count_rays: false,
        };
        let (scene, start) = cornell(settings.aspect())?;
        let mut live = LiveRenderer::prepare(
            &context,
            &scene,
            start,
            settings,
            GpuConfig::default(),
            wgpu::TextureFormat::Rgba8UnormSrgb,
        )?;
        let first = trace_and_read(&context, &mut live, 1)?;
        trace_and_read(&context, &mut live, 2)?;
        live.set_exposure(&context, 2.0)?;
        assert_eq!(live.samples(), 2);
        let capped = trace_and_read(&context, &mut live, 3)?;
        assert_eq!(capped, trace_and_read(&context, &mut live, 3)?);
        live.invalidate();
        assert_ne!(first, trace_and_read(&context, &mut live, 1)?);

        let up = Vec3::new(0.0, 1.0, 0.0);
        let position = start.origin() + Vec3::new(0.15, 0.0, 0.0);
        let moved = Camera::look_at(
            position,
            position + start.forward(),
            up,
            40.0,
            settings.aspect(),
        )?;
        let rotated = Camera::look_at(
            position,
            position + start.forward() + Vec3::new(0.05, 0.0, 0.0),
            up,
            40.0,
            settings.aspect(),
        )?;
        let zoomed = Camera::look_at(
            position,
            position + rotated.forward(),
            up,
            54.0,
            settings.aspect(),
        )?;
        for camera in [moved, rotated, zoomed] {
            live.set_camera(camera);
            trace_and_read(&context, &mut live, 1)?;
            trace_and_read(&context, &mut live, 2)?;
        }
        live.set_view(View::Normals, Technique::NextEvent);
        let normals = trace_and_read(&context, &mut live, 1)?;
        assert_eq!(normals, trace_and_read(&context, &mut live, 1)?);
        live.set_view(View::Beauty, Technique::BsdfOnly);
        trace_and_read(&context, &mut live, 1)?;
        live.set_view(View::Beauty, Technique::NextEvent);
        trace_and_read(&context, &mut live, 1)?;
        trace_and_read(&context, &mut live, 2)?;

        [settings.width, settings.height] = [83, 49];
        let wide = Camera::look_at(
            position,
            position + zoomed.forward(),
            up,
            54.0,
            settings.aspect(),
        )?;
        live.resize(&context, [settings.width, settings.height], wide)?;
        assert_eq!(trace_and_read(&context, &mut live, 1)?.len(), 83 * 49);
        trace_and_read(&context, &mut live, 2)?;

        let emitter = scene.light().unwrap();
        let relocated = scene.with_light(Some(QuadLight::new(
            emitter.origin + Vec3::new(0.35, 0.0, 0.0),
            emitter.edge_u,
            emitter.edge_v,
            emitter.radiance(),
        )?))?;
        live.replace_scene(&context, &relocated, wide)?;
        let updated = trace_and_read(&context, &mut live, 1)?;
        settings.spp = 1;
        settings.seed = settings.seed.wrapping_add(live.history.generation);
        let mut replay = LiveRenderer::prepare(
            &context,
            &relocated,
            wide,
            settings,
            GpuConfig::default(),
            live.format,
        )?;
        assert_eq!(updated, trace_and_read(&context, &mut replay, 1)?);
        trace_and_read(&context, &mut live, 2)?;
        let dark = scene.with_light(None)?;
        live.replace_scene(&context, &dark, wide)?;
        let dark_pixels = trace_and_read(&context, &mut live, 1)?;
        assert!(dark_pixels.iter().all(|pixel| pixel[..3] == [0.0; 3]));
        trace_and_read(&context, &mut live, 2)?;
        println!(
            "{}: GPU history for movement, rotation, FOV, normals, integrator, resize, emitter and scene; cap, exposure and reset RNG verified",
            context.adapter.name
        );
        Ok(())
    }
}
