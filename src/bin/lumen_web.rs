fn main() {}

#[cfg(target_arch = "wasm32")]
mod browser {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use lumen::camera::CameraPose;
    use lumen::gpu::{GpuConfig, GpuContext, GpuResult, LiveRenderer};
    use lumen::integrator::Technique;
    use lumen::math::Vec3;
    use lumen::motion::MotionPath;
    use lumen::playground::LightControl;
    use lumen::render_settings::{RenderSettings, View};
    use lumen::scene::{cornell, cornell_playground};
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_futures::JsFuture;
    use web_sys::HtmlCanvasElement;
    use web_sys::js_sys::Promise;

    const LIMIT: u32 = 2;
    const CAP: u32 = 128;

    #[wasm_bindgen]
    pub struct BrowserViewer {
        instance: wgpu::Instance,
        surface: wgpu::Surface<'static>,
        config: wgpu::SurfaceConfiguration,
        context: GpuContext,
        canvas: HtmlCanvasElement,
        renderer: LiveRenderer,
        start: CameraPose,
        pose: CameraPose,
        path: MotionPath,
        light: Option<LightControl>,
        view: View,
        submitted: u32,
        completed: Arc<AtomicU32>,
        present: bool,
        reconfigure: bool,
        recovery_attempts: u8,
    }

    impl Drop for BrowserViewer {
        fn drop(&mut self) {
            self.context.device.destroy();
        }
    }

    #[wasm_bindgen]
    impl BrowserViewer {
        pub async fn open(
            canvas: HtmlCanvasElement,
            width: u32,
            height: u32,
            playground: bool,
        ) -> Result<BrowserViewer, JsValue> {
            Self::create(canvas, [width, height], playground)
                .await
                .map_err(js_error)
        }

        pub fn adapter(&self) -> String {
            self.context.adapter.name.clone()
        }

        pub fn samples(&self) -> u32 {
            self.renderer.samples()
        }

        pub fn needs_sample(&self) -> bool {
            self.renderer.needs_sample()
        }

        pub fn completed(&self) -> u32 {
            self.completed.load(Ordering::Relaxed)
        }

        pub fn check(&self) -> Result<(), JsValue> {
            self.context.check_failure().map_err(js_error)
        }

        pub fn resize(
            &mut self,
            width: u32,
            height: u32,
            film_width: u32,
            film_height: u32,
        ) -> Result<(), JsValue> {
            self.resize_inner([width, height], [film_width, film_height])
                .map_err(js_error)
        }

        pub fn reset(&mut self) -> Result<(), JsValue> {
            self.end_light_drag();
            self.pose = self.start;
            self.renderer
                .set_camera(self.pose.camera(self.renderer.extent()).map_err(js_error)?);
            self.renderer.invalidate();
            Ok(())
        }

        pub fn set_normals(&mut self, enabled: bool) {
            self.view = if enabled { View::Normals } else { View::Beauty };
            self.renderer.set_view(self.view, Technique::NextEvent);
        }

        pub fn light_target(&self, u: f32, v: f32) -> bool {
            self.light.as_ref().is_some_and(|light| {
                self.light_ray(u, v, false)
                    .is_some_and(|ray| light.pick(ray).is_some())
            })
        }

        pub fn begin_light_drag(&mut self, u: f32, v: f32) -> bool {
            let ray = self.light_ray(u, v, false);
            self.light
                .as_mut()
                .zip(ray)
                .is_some_and(|(light, ray)| light.begin_drag(ray))
        }

        pub fn drag_light(&mut self, u: f32, v: f32) -> Result<bool, JsValue> {
            let Some(ray) = self.light_ray(u, v, true) else {
                return Ok(false);
            };
            self.update_light(|light| light.drag(ray)).map_err(js_error)
        }

        pub fn end_light_drag(&mut self) {
            if let Some(light) = &mut self.light {
                light.end_drag();
            }
        }

        pub fn nudge_light(&mut self, x: i8, z: i8) -> Result<bool, JsValue> {
            self.update_light(|light| light.nudge(x.clamp(-1, 1), z.clamp(-1, 1)))
                .map_err(js_error)
        }

        pub fn reset_light(&mut self) -> Result<bool, JsValue> {
            self.update_light(LightControl::reset).map_err(js_error)
        }

        pub fn stage_light_benchmark(&mut self, seconds: Option<f32>) -> Result<(), JsValue> {
            if self.light.is_none() {
                return Err(JsValue::from_str(
                    "benchmark: the playground scene is required",
                ));
            }
            if let Some(seconds) = seconds {
                self.update_light(|light| light.script(seconds))
                    .map_err(js_error)?;
            }
            self.renderer.invalidate();
            Ok(())
        }

        pub fn packed_triangles(&self) -> u32 {
            self.renderer.triangle_count()
        }

        /// Return true only when a frame was submitted to the canvas.
        pub fn draw(
            &mut self,
            seconds: f32,
            movement: u8,
            dx: f32,
            dy: f32,
            path_time: Option<f32>,
        ) -> Result<bool, JsValue> {
            self.render(seconds, movement, dx, dy, path_time)
                .map_err(js_error)
        }

        /// Profile a separate, single compute pass after draining the timed run.
        pub async fn profile_sample(&mut self, seconds: f32) -> Result<Option<f64>, JsValue> {
            if !self
                .context
                .device
                .features()
                .contains(wgpu::Features::TIMESTAMP_QUERY)
            {
                return Ok(None);
            }
            if self.submitted != self.completed() || !seconds.is_finite() {
                return Err(js_error(
                    "profile requires a drained queue and a finite path time",
                ));
            }
            let device = &self.context.device;
            let query = device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("Cornell compute timing"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            });
            let buffer = |label, usage| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size: 16,
                    usage,
                    mapped_at_creation: false,
                })
            };
            let resolve_buffer = buffer(
                "resolve Cornell timing",
                wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            );
            let staging = buffer(
                "read Cornell timing",
                wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            );
            self.pose = self.path.pose(self.start, seconds);
            self.renderer
                .set_camera(self.pose.camera(self.renderer.extent()).map_err(js_error)?);
            self.renderer.invalidate();
            let mut encoder = device.create_command_encoder(&Default::default());
            self.renderer
                .record_sample(
                    &self.context,
                    &mut encoder,
                    Some(wgpu::ComputePassTimestampWrites {
                        query_set: &query,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }),
                )
                .map_err(js_error)?;
            encoder.resolve_query_set(&query, 0..2, &resolve_buffer, 0);
            encoder.copy_buffer_to_buffer(&resolve_buffer, 0, &staging, 0, 16);
            self.context.queue.submit([encoder.finish()]);
            let map = Promise::new(&mut |resolve, reject| {
                staging
                    .slice(..)
                    .map_async(wgpu::MapMode::Read, move |result| match result {
                        Ok(()) => {
                            let _ = resolve.call0(&JsValue::UNDEFINED);
                        }
                        Err(error) => {
                            let _ = reject.call1(&JsValue::UNDEFINED, &js_error(error));
                        }
                    });
            });
            JsFuture::from(map).await?;
            let data = staging.slice(..).get_mapped_range().map_err(js_error)?;
            let timestamp =
                |offset| u64::from_le_bytes(data[offset..offset + 8].try_into().unwrap());
            let ticks = timestamp(8)
                .checked_sub(timestamp(0))
                .filter(|&ticks| ticks > 0);
            drop(data);
            staging.unmap();
            Ok(ticks.map(|ticks| {
                ticks as f64 * f64::from(self.context.queue.get_timestamp_period()) / 1e6
            }))
        }
    }

    impl BrowserViewer {
        async fn create(
            canvas: HtmlCanvasElement,
            extent: [u32; 2],
            playground: bool,
        ) -> GpuResult<Self> {
            let [width, height] = extent;
            let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
            descriptor.backends = wgpu::Backends::BROWSER_WEBGPU;
            let instance = wgpu::Instance::new(descriptor);
            let surface = instance
                .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
                .map_err(|error| format!("surface: {error}"))?;
            let context = GpuContext::request_for(&instance, Some(&surface)).await?;
            let config = surface_config(&context, &surface, [canvas.width(), canvas.height()])?;
            let settings = RenderSettings {
                width,
                height,
                spp: CAP,
                seed: 42,
                bounce_cap: 3,
                technique: Technique::NextEvent,
                view: View::Beauty,
                count_rays: false,
            };
            let (scene, camera) = if playground {
                cornell_playground(settings.aspect())?
            } else {
                cornell(settings.aspect())?
            };
            let memory = context
                .device
                .push_error_scope(wgpu::ErrorFilter::OutOfMemory);
            let internal = context.device.push_error_scope(wgpu::ErrorFilter::Internal);
            let validation = context
                .device
                .push_error_scope(wgpu::ErrorFilter::Validation);
            surface.configure(&context.device, &config);
            let prepared = LiveRenderer::prepare(
                &context,
                &scene,
                camera,
                settings,
                GpuConfig::default(),
                config.format,
            );
            let validation = validation.pop();
            let internal = internal.pop();
            let memory = memory.pop();
            let errors = [validation.await, internal.await, memory.await];
            if let Some(error) = errors.into_iter().flatten().next() {
                context.device.destroy();
                return Err(format!("pipeline: {error}").into());
            }
            let renderer = prepared.map_err(|error| {
                context.device.destroy();
                format!("pipeline: {error}")
            })?;
            context.check_failure()?;
            let start = CameraPose::from_camera(camera);
            Ok(Self {
                instance,
                surface,
                config,
                context,
                canvas,
                renderer,
                start,
                pose: start,
                path: MotionPath::load("cornell")?,
                light: LightControl::for_scene(&scene),
                view: View::Beauty,
                submitted: 0,
                completed: Arc::new(AtomicU32::new(0)),
                present: true,
                reconfigure: false,
                recovery_attempts: 0,
            })
        }

        fn light_ray(&self, u: f32, v: f32, captured: bool) -> Option<lumen::math::Ray> {
            let extent = [self.config.width, self.config.height];
            self.renderer.pointer_ray(
                extent,
                [u * extent[0] as f32, v * extent[1] as f32],
                captured,
            )
        }

        fn update_light(
            &mut self,
            update: impl FnOnce(&mut LightControl) -> bool,
        ) -> GpuResult<bool> {
            let Some(light) = &mut self.light else {
                return Ok(false);
            };
            if update(light) {
                self.renderer.set_light_position(light.position())
            } else {
                Ok(false)
            }
        }

        fn resize_inner(&mut self, surface: [u32; 2], film: [u32; 2]) -> GpuResult<()> {
            let max = self.context.device.limits().max_texture_dimension_2d;
            if surface
                .into_iter()
                .chain(film)
                .any(|dimension| dimension == 0 || dimension > max)
            {
                return Err(
                    format!("limits: surface and film dimensions must be in 1..={max}").into(),
                );
            }
            if [self.config.width, self.config.height] != surface {
                self.canvas.set_width(surface[0]);
                self.canvas.set_height(surface[1]);
                self.config.width = surface[0];
                self.config.height = surface[1];
                self.reconfigure = true;
            }
            if self.renderer.extent() != film {
                self.renderer
                    .resize(&self.context, film, self.pose.camera(film)?)?;
            }
            self.present = true;
            Ok(())
        }

        fn render(
            &mut self,
            seconds: f32,
            movement: u8,
            dx: f32,
            dy: f32,
            path_time: Option<f32>,
        ) -> GpuResult<bool> {
            self.context.check_failure()?;
            if self.submitted.wrapping_sub(self.completed()) >= LIMIT {
                return Ok(false);
            }
            let mut pose = self.pose;
            if let Some(seconds) = path_time {
                pose = self.path.pose(self.start, seconds);
            } else {
                if dx != 0.0 || dy != 0.0 {
                    pose.look(f64::from(dx), f64::from(dy));
                }
                let axis = |up: u8, down: u8| {
                    f32::from(movement & up != 0) - f32::from(movement & down != 0)
                };
                let direction = Vec3::new(axis(8, 4), axis(32, 16), axis(1, 2));
                pose.advance(direction, 1.5, seconds);
            }
            let moving = pose != self.pose;
            if !moving && !self.present && !self.renderer.needs_sample() {
                return Ok(false);
            }
            let Some(frame) = self.acquire()? else {
                return Ok(false);
            };
            if moving {
                self.renderer
                    .set_camera(pose.camera(self.renderer.extent())?);
                self.pose = pose;
            }
            let mut encoder = self
                .context
                .device
                .create_command_encoder(&Default::default());
            self.renderer
                .record_sample(&self.context, &mut encoder, None)?;
            if path_time.is_some() && self.renderer.samples() != 1 {
                return Err("benchmark: moving frame had more than one sample".into());
            }
            self.renderer.record_display(
                &mut encoder,
                &frame.texture.create_view(&Default::default()),
                [self.config.width, self.config.height],
            );
            self.context.queue.submit([encoder.finish()]);
            self.context.queue.present(frame);
            self.present = false;
            self.submitted = self.submitted.wrapping_add(1);
            let serial = self.submitted;
            let completed = self.completed.clone();
            self.context.queue.on_submitted_work_done(move || {
                completed.fetch_max(serial, Ordering::Relaxed);
            });
            Ok(true)
        }

        fn acquire(&mut self) -> GpuResult<Option<wgpu::SurfaceTexture>> {
            use wgpu::CurrentSurfaceTexture::*;
            if self.reconfigure {
                self.surface.configure(&self.context.device, &self.config);
                self.reconfigure = false;
            }
            match self.surface.get_current_texture() {
                Success(frame) => {
                    self.recovery_attempts = 0;
                    return Ok(Some(frame));
                }
                Suboptimal(frame) => {
                    self.recovery_attempts = 0;
                    self.reconfigure = true;
                    return Ok(Some(frame));
                }
                Timeout | Occluded => return Ok(None),
                Outdated => self.reconfigure = true,
                Lost => {
                    self.context.check_failure()?;
                    self.surface = self
                        .instance
                        .create_surface(wgpu::SurfaceTarget::Canvas(self.canvas.clone()))
                        .map_err(|error| format!("surface: {error}"))?;
                    self.config = surface_config(
                        &self.context,
                        &self.surface,
                        [self.config.width, self.config.height],
                    )?;
                    self.renderer
                        .set_format(&self.context, self.config.format)?;
                    self.reconfigure = true;
                }
                Validation => return Err("surface: canvas acquisition failed validation".into()),
            }
            self.recovery_attempts += 1;
            if self.recovery_attempts >= 8 {
                return Err("surface: the canvas could not be restored".into());
            }
            Ok(None)
        }
    }

    fn surface_config(
        context: &GpuContext,
        surface: &wgpu::Surface<'_>,
        [width, height]: [u32; 2],
    ) -> GpuResult<wgpu::SurfaceConfiguration> {
        let caps = context.surface_capabilities(surface);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|format| format.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .ok_or("surface: no matching canvas format")?;
        Ok(wgpu::SurfaceConfiguration {
            width,
            height,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            color_space: wgpu::SurfaceColorSpace::Auto,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: LIMIT,
            alpha_mode: wgpu::CompositeAlphaMode::Opaque,
            view_formats: Vec::new(),
        })
    }

    fn js_error(error: impl std::fmt::Display) -> JsValue {
        JsValue::from_str(&error.to_string())
    }
}
