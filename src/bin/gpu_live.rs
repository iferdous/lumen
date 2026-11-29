#[path = "gpu_live/capture.rs"]
mod capture;
#[path = "gpu_live/exercise.rs"]
mod exercise;
#[path = "gpu_live/input.rs"]
mod input;
#[path = "gpu_live/measure.rs"]
mod measure;
#[path = "gpu_live/offscreen.rs"]
mod offscreen;
#[path = "gpu_live/surface.rs"]
mod surface;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use clap::{Parser, ValueEnum};
use lumen::assets::{SPONZA_OBJ, load_sponza};
use lumen::camera::{Camera, CameraPose as Pose};
use lumen::gpu::{GpuConfig, GpuContext, GpuResult, LiveRenderer};
use lumen::integrator::Technique;
use lumen::playground::LightControl;
use lumen::render::{RenderSettings, View};
use lumen::scene::{Scene, cornell, cornell_playground};
use serde_json::{Value, json};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize, Size};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, CursorIcon, Window, WindowId, WindowLevel};

use capture::Capture;
use exercise::Exercise;
use input::Input;
use measure::Benchmark;
use surface::{Frame, Presentation};

const MAX_FRAMES_IN_FLIGHT: u64 = 2;
const COMPLETION_RETRY: Duration = Duration::from_millis(2);

struct FrameQueue {
    submitted: u64,
    completed: Arc<AtomicU64>,
    observed: u64,
    last_progress: Instant,
}

impl FrameQueue {
    fn new() -> Self {
        Self {
            submitted: 0,
            completed: Arc::new(AtomicU64::new(0)),
            observed: 0,
            last_progress: Instant::now(),
        }
    }

    fn track(&mut self, queue: &wgpu::Queue) {
        if self.submitted == self.observed {
            self.last_progress = Instant::now();
        }
        self.submitted += 1;
        let index = self.submitted;
        let completed = self.completed.clone();
        queue.on_submitted_work_done(move || {
            completed.fetch_max(index, Ordering::Relaxed);
        });
    }

    fn pending(&mut self, context: &GpuContext) -> GpuResult<u64> {
        context.device.poll(wgpu::PollType::Poll)?;
        context.check_failure()?;
        let completed = self.completed.load(Ordering::Relaxed);
        if completed != self.observed {
            self.observed = completed;
            self.last_progress = Instant::now();
        }
        let pending = self.submitted - completed;
        if pending > 0 && self.last_progress.elapsed() > Duration::from_secs(10) {
            return Err("Metal/GPU queue stopped completing live frames for ten seconds".into());
        }
        Ok(pending)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum SceneId {
    Cornell,
    CornellPlayground,
    Sponza,
}

impl SceneId {
    fn name(self) -> &'static str {
        match self {
            Self::Cornell => "Cornell",
            Self::CornellPlayground => "Cornell light playground",
            Self::Sponza => "Sponza",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Cornell => "cornell",
            Self::CornellPlayground => "cornell-playground",
            Self::Sponza => "sponza",
        }
    }

    fn speed(self) -> f32 {
        match self {
            Self::Cornell | Self::CornellPlayground => 1.5,
            Self::Sponza => 4.0,
        }
    }

    fn load(self, obj: &Path, [width, height]: [u32; 2]) -> GpuResult<(Scene, Camera)> {
        let aspect = width as f32 / height as f32;
        match self {
            Self::Cornell => Ok(cornell(aspect)?),
            Self::CornellPlayground => Ok(cornell_playground(aspect)?),
            Self::Sponza => {
                let (scene, camera, report) = load_sponza(obj, aspect)?;
                eprintln!("import={report:?}");
                Ok((scene, camera))
            }
        }
    }

    fn camera_path(self) -> &'static str {
        match self {
            Self::CornellPlayground => "cornell",
            _ => self.key(),
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum LightBenchmark {
    Drag,
    Stationary,
}

#[derive(Parser)]
#[command(version, about = "Open the native progressive GPU viewer")]
struct Args {
    #[arg(long, value_enum, default_value = "cornell")]
    scene: SceneId,
    #[arg(long, default_value = SPONZA_OBJ)]
    obj: PathBuf,
    /// Internal render width in pixels.
    #[arg(long, default_value_t = 800)]
    width: u32,
    /// Internal render height in pixels.
    #[arg(long, default_value_t = 600)]
    height: u32,
    /// Stationary accumulation cap.
    #[arg(long, default_value_t = 256)]
    cap: u32,
    #[arg(long, default_value_t = 42)]
    seed: u32,
    #[arg(long, default_value_t = 3)]
    bounces: u32,
    #[arg(long, default_value_t = 8)]
    workgroup: u32,
    /// Request immediate presentation where available.
    #[arg(long)]
    uncapped: bool,
    /// Run the fixed camera path, write raw frame timings, and exit.
    #[arg(long, conflicts_with = "record")]
    benchmark: Option<PathBuf>,
    #[arg(long, default_value_t = 60, requires = "benchmark")]
    seconds: u64,
    #[arg(long, default_value_t = 10, requires = "benchmark")]
    warmup: u64,
    /// Time the playground at a fixed camera, resetting to 1 spp every frame.
    #[arg(long, value_enum, requires = "benchmark")]
    light_benchmark: Option<LightBenchmark>,
    /// Keep the measured window above ordinary desktop windows.
    #[arg(long, requires = "benchmark")]
    keep_visible: bool,
    /// Benchmark into a GPU texture without opening a window.
    #[arg(long, requires = "benchmark", conflicts_with_all = ["keep_visible", "light_benchmark", "uncapped"])]
    offscreen: bool,
    /// Capture a scripted move followed by settling into numbered PNGs.
    #[arg(long)]
    record: Option<PathBuf>,
    /// Exercise resize, minimize, restore and redraw on a real native window.
    #[arg(long, conflicts_with_all = ["benchmark", "record"])]
    verify_window: Option<PathBuf>,
}

struct App {
    args: Args,
    active: Option<Viewer>,
    error: Option<String>,
    exercise: Option<Exercise>,
    closing: bool,
}

struct Viewer {
    window: Arc<Window>,
    instance: wgpu::Instance,
    context: GpuContext,
    surface: Presentation,
    renderer: LiveRenderer,
    scene: SceneId,
    light: Option<LightControl>,
    base_extent: [u32; 2],
    half_size: bool,
    start_pose: Pose,
    pose: Pose,
    controls: Input,
    view: View,
    technique: Technique,
    exposure: f32,
    occluded: bool,
    needs_present: bool,
    retry_at: Option<Instant>,
    last_frame: Option<Instant>,
    last_title: Option<Instant>,
    benchmark: Option<Benchmark>,
    capture: Option<Capture>,
    frame_queue: FrameQueue,
    initial_surface: [u32; 2],
    initial_scale: f64,
    initial_refresh: Option<u32>,
}

impl Viewer {
    fn open(el: &ActiveEventLoop, args: &Args) -> GpuResult<Self> {
        if args.light_benchmark.is_some() && args.scene != SceneId::CornellPlayground {
            return Err("--light-benchmark requires --scene cornell-playground".into());
        }
        let base_extent = [args.width, args.height];
        let (scene, camera) = args.scene.load(&args.obj, base_extent)?;
        let scripted = args.benchmark.is_some() || args.record.is_some();
        let size = if scripted {
            Size::Physical(PhysicalSize::new(args.width, args.height))
        } else {
            Size::Logical(LogicalSize::new(
                f64::from(args.width),
                f64::from(args.height),
            ))
        };
        let window = Arc::new(
            el.create_window(
                Window::default_attributes()
                    .with_title("Lumen")
                    .with_inner_size(size)
                    .with_resizable(!scripted)
                    .with_window_level(if args.keep_visible {
                        WindowLevel::AlwaysOnTop
                    } else {
                        WindowLevel::Normal
                    }),
            )?,
        );
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(
                Box::new(el.owned_display_handle()),
            ));
        let native_surface = instance.create_surface(window.clone())?;
        let context =
            pollster::block_on(GpuContext::request_for(&instance, Some(&native_surface)))?;
        let surface = Presentation::new(
            native_surface,
            &context,
            window.inner_size(),
            args.uncapped || args.benchmark.is_some(),
            args.record.is_some(),
        )?;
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
        let renderer =
            LiveRenderer::prepare(&context, &scene, camera, settings, config, surface.format())?;
        let benchmark = args
            .benchmark
            .clone()
            .map(|path| {
                Benchmark::new(
                    path,
                    args.seconds,
                    args.warmup,
                    args.scene.camera_path(),
                    &context,
                )
            })
            .transpose()?;
        let capture = args
            .record
            .clone()
            .map(|path| {
                Capture::new(
                    &context,
                    path,
                    args.scene.key(),
                    surface.extent(),
                    surface.format(),
                )
            })
            .transpose()?;
        let pose = Pose::from_camera(camera);
        let initial_surface = surface.extent();
        let initial_scale = window.scale_factor();
        let initial_refresh = window
            .current_monitor()
            .and_then(|m| m.refresh_rate_millihertz());
        eprintln!(
            "scene={} internal={}×{} surface={}×{} scale={initial_scale} present={:?} refresh_millihertz={initial_refresh:?} adapter={:?} backend={:?}",
            args.scene.name(),
            args.width,
            args.height,
            initial_surface[0],
            initial_surface[1],
            surface.mode(),
            context.adapter.name,
            context.adapter.backend
        );
        let active = Self {
            window,
            instance,
            context,
            surface,
            renderer,
            scene: args.scene,
            light: LightControl::for_scene(&scene),
            base_extent,
            half_size: false,
            start_pose: pose,
            pose,
            controls: Input::default(),
            view: View::Beauty,
            technique: Technique::NextEvent,
            exposure: 1.0,
            occluded: false,
            needs_present: true,
            retry_at: None,
            last_frame: None,
            last_title: None,
            benchmark,
            capture,
            frame_queue: FrameQueue::new(),
            initial_surface,
            initial_scale,
            initial_refresh,
        };
        if active.light.is_some() && !scripted {
            eprintln!("Drag the ceiling light, use arrow keys to move it, or press L to reset it.");
        }
        active.window.focus_window();
        active.window.request_redraw();
        Ok(active)
    }

    fn scripted(&self) -> bool {
        self.benchmark.is_some() || self.capture.is_some()
    }

    fn ready(&self) -> bool {
        self.surface.drawable() && !self.occluded && self.window.is_minimized() != Some(true)
    }

    fn resize(&mut self, size: PhysicalSize<u32>) -> GpuResult<()> {
        self.end_pointer();
        self.surface.resize(&self.context, size)?;
        self.needs_present = true;
        self.retry_at = None;
        self.last_frame = None;
        Ok(())
    }

    fn sync_camera(&mut self) -> GpuResult<()> {
        self.renderer
            .set_camera(self.pose.camera(self.renderer.extent())?);
        Ok(())
    }

    fn scene(&mut self, scene: SceneId, obj: &Path) -> GpuResult<()> {
        if scene != self.scene {
            self.end_pointer();
            let (world, camera) = scene.load(obj, self.renderer.extent())?;
            self.renderer.replace_scene(&self.context, &world, camera)?;
            self.light = LightControl::for_scene(&world);
            self.scene = scene;
            self.pose = Pose::from_camera(camera);
            self.start_pose = self.pose;
        }
        Ok(())
    }

    fn key(
        &mut self,
        key: KeyCode,
        state: ElementState,
        repeat: bool,
        args: &Args,
    ) -> GpuResult<()> {
        let pressed = state == ElementState::Pressed;
        self.controls.movement_key(key, pressed);
        if pressed && self.light.is_some() {
            let step = match key {
                KeyCode::ArrowLeft => Some((-1, 0)),
                KeyCode::ArrowRight => Some((1, 0)),
                KeyCode::ArrowUp => Some((0, -1)),
                KeyCode::ArrowDown => Some((0, 1)),
                _ => None,
            };
            if let Some((x, z)) = step {
                return self.update_light(|light| light.nudge(x, z));
            }
            if key == KeyCode::KeyL && !repeat {
                self.end_pointer();
                return self.update_light(LightControl::reset);
            }
        }
        if !pressed || repeat {
            return Ok(());
        }
        match key {
            KeyCode::Space => {
                self.view = if self.view == View::Normals {
                    View::Beauty
                } else {
                    View::Normals
                };
                self.renderer.set_view(self.view, self.technique);
            }
            KeyCode::KeyR => {
                self.end_pointer();
                self.pose = self.start_pose;
                self.sync_camera()?;
                self.renderer.invalidate();
            }
            KeyCode::BracketLeft | KeyCode::BracketRight => {
                self.end_pointer();
                self.pose.zoom(if key == KeyCode::BracketLeft {
                    -5.0
                } else {
                    5.0
                });
                self.sync_camera()?;
            }
            KeyCode::KeyI => {
                self.technique = match self.technique {
                    Technique::NextEvent => Technique::BsdfOnly,
                    Technique::BsdfOnly => Technique::NextEvent,
                };
                self.renderer.set_view(self.view, self.technique);
            }
            KeyCode::Minus | KeyCode::Equal => {
                let factor = if key == KeyCode::Equal {
                    2.0_f32.sqrt()
                } else {
                    0.5_f32.sqrt()
                };
                self.exposure = (self.exposure * factor).clamp(0.015625, 64.0);
                self.renderer.set_exposure(&self.context, self.exposure)?;
            }
            KeyCode::KeyT => {
                self.end_pointer();
                let next = !self.half_size;
                let extent = if next {
                    self.base_extent.map(|n| (n / 2).max(1))
                } else {
                    self.base_extent
                };
                self.renderer
                    .resize(&self.context, extent, self.pose.camera(extent)?)?;
                self.half_size = next;
            }
            KeyCode::Digit1 => self.try_scene(SceneId::Cornell, &args.obj)?,
            KeyCode::Digit2 => self.try_scene(SceneId::Sponza, &args.obj)?,
            KeyCode::Digit3 => self.try_scene(SceneId::CornellPlayground, &args.obj)?,
            _ => return Ok(()),
        }
        if self.renderer.samples() == 0 {
            self.last_title = None;
        }
        self.needs_present = true;
        Ok(())
    }

    fn dragging_light(&self) -> bool {
        self.light.as_ref().is_some_and(LightControl::is_dragging)
    }

    fn update_light(&mut self, update: impl FnOnce(&mut LightControl) -> bool) -> GpuResult<()> {
        if let Some(light) = &mut self.light
            && update(light)
        {
            self.renderer.set_light_position(light.position())?;
            self.needs_present = true;
            self.last_title = None;
        }
        Ok(())
    }

    fn end_pointer(&mut self) {
        self.controls.dragging = false;
        if let Some(light) = &mut self.light
            && light.is_dragging()
        {
            light.end_drag();
            let _ = self.window.set_cursor_grab(CursorGrabMode::None);
            self.window.set_cursor(CursorIcon::Default);
        }
    }

    fn press_pointer(&mut self) {
        self.end_pointer();
        if let Some(light) = &mut self.light
            && let Some((x, y)) = self.controls.cursor
            && let Some(ray) =
                self.renderer
                    .pointer_ray(self.surface.extent(), [x as f32, y as f32], false)
            && light.begin_drag(ray)
        {
            // AppKit delivers mouseDragged/mouseUp to the view which received mouseDown.
            // Other backends can also confine the pointer where they support it.
            let _ = self.window.set_cursor_grab(CursorGrabMode::Confined);
            self.window.set_cursor(CursorIcon::Grabbing);
        } else {
            self.controls.dragging = true;
        }
    }

    fn move_pointer(&mut self, point: (f64, f64)) -> GpuResult<()> {
        let previous = self.controls.cursor.replace(point);
        if self.dragging_light() {
            if let Some(ray) = self.renderer.pointer_ray(
                self.surface.extent(),
                [point.0 as f32, point.1 as f32],
                true,
            ) {
                self.update_light(|light| light.drag(ray))?;
            }
        } else if let Some((x, y)) = previous
            && self.controls.dragging
        {
            let scale = self.window.scale_factor();
            self.pose.look((point.0 - x) / scale, (point.1 - y) / scale);
            self.sync_camera()?;
        }
        Ok(())
    }

    fn try_scene(&mut self, scene: SceneId, obj: &Path) -> GpuResult<()> {
        if let Err(error) = self.scene(scene, obj) {
            self.context.check_failure()?;
            eprintln!("Could not open {}: {error}", scene.name());
            self.window
                .set_title(&format!("Lumen · Could not open {}", scene.name()));
            self.last_title = Some(Instant::now());
        }
        Ok(())
    }

    fn retry(&mut self, now: Instant, reason: &'static str) {
        let delay = if matches!(
            reason,
            "timeout" | "occluded" | "window hidden" | "zero-size"
        ) {
            100
        } else {
            16
        };
        self.retry_at = Some(now + Duration::from_millis(delay));
        if let Some(bench) = &mut self.benchmark {
            bench.skipped(now, reason);
        }
    }

    fn draw(&mut self, args: &Args) -> GpuResult<bool> {
        let now = Instant::now();
        let pending = self.frame_queue.pending(&self.context)?;
        if self
            .benchmark
            .as_ref()
            .is_some_and(|bench| bench.complete(now))
        {
            if pending > 0 {
                self.retry_at = Some(now + COMPLETION_RETRY);
                return Ok(false);
            }
            let metadata = self.metadata(args)?;
            self.benchmark
                .as_mut()
                .unwrap()
                .finish(&self.context, metadata)?;
            return Ok(true);
        }
        if !self.ready() {
            self.last_frame = None;
            if self.scripted() {
                self.retry(now, "window hidden");
            }
            return Ok(false);
        }
        if self.retry_at.is_some_and(|at| at > now) {
            return Ok(false);
        }
        if pending >= MAX_FRAMES_IN_FLIGHT {
            self.retry_at = Some(now + COMPLETION_RETRY);
            return Ok(false);
        }
        if self.scripted()
            && (self.surface.extent() != self.initial_surface
                || self.window.scale_factor() != self.initial_scale)
        {
            return Err("surface extent or scale changed during a fixed-resolution run".into());
        }
        let frame = match self
            .surface
            .acquire(&self.instance, &self.window, &self.context)?
        {
            Frame::Ready(frame) => frame,
            Frame::Retry(reason) => {
                self.retry(now, reason);
                return Ok(false);
            }
        };
        self.retry_at = None;
        self.renderer
            .set_format(&self.context, self.surface.format())?;
        let now = Instant::now();
        let delta = self.last_frame.map(|previous| now - previous);
        let prior_pose = self.pose;
        let mut light_update_ms = None;
        if let Some(bench) = &mut self.benchmark {
            let time = bench.path_time(now);
            if let Some(mode) = args.light_benchmark {
                let start = Instant::now();
                if matches!(mode, LightBenchmark::Drag) {
                    self.update_light(|light| light.script(time))?;
                }
                self.renderer.invalidate();
                light_update_ms = Some(start.elapsed().as_secs_f64() * 1e3);
            } else {
                self.pose = bench.path.pose(self.start_pose, time);
            }
        } else if let Some(capture) = &self.capture {
            self.pose = capture.pose(self.start_pose);
            if let Some(time) = capture.light_time() {
                self.update_light(|light| light.script(time))?;
            }
        } else if !self.dragging_light() {
            self.controls.advance(
                &mut self.pose,
                self.scene.speed(),
                delta.map_or(1.0 / 60.0, |d| d.as_secs_f32()),
            );
        }
        if self.pose != prior_pose {
            self.sync_camera()?;
        }
        let slot = if let Some(bench) = &mut self.benchmark {
            bench.reserve(&self.context, now)?
        } else {
            None
        };
        let timings = slot.map(|index| self.benchmark.as_ref().unwrap().timestamps(index));
        let mut encoder = self
            .context
            .device
            .create_command_encoder(&Default::default());
        self.renderer
            .record_sample(&self.context, &mut encoder, timings)?;
        if self.benchmark.is_some() && self.renderer.samples() != 1 {
            return Err("the benchmark requires exactly one sample per submitted frame".into());
        }
        let target = frame.texture.create_view(&Default::default());
        self.renderer
            .record_display(&mut encoder, &target, self.surface.extent());
        if let Some(slot) = slot {
            self.benchmark.as_ref().unwrap().resolve(slot, &mut encoder);
        }
        if let Some(capture) = &self.capture {
            capture.copy(&mut encoder, &frame.texture)?;
        }
        let submitted = self.context.queue.submit([encoder.finish()]);
        self.window.pre_present_notify();
        self.context.queue.present(frame);
        let end = Instant::now();
        if let Some(bench) = &mut self.benchmark {
            bench.record_frame(end, now, slot, light_update_ms);
        }
        self.frame_queue.track(&self.context.queue);
        if let Some(capture) = &mut self.capture {
            capture.save(
                &self.context,
                submitted,
                self.renderer.samples(),
                self.renderer.extent(),
            )?;
            if capture.complete() {
                return Ok(true);
            }
        }
        self.last_frame = Some(now);
        self.needs_present = false;
        self.title(now, delta);
        Ok(false)
    }

    fn title(&mut self, now: Instant, delta: Option<Duration>) {
        if !self.renderer.needs_sample()
            || self
                .last_title
                .is_none_or(|t| now - t >= Duration::from_millis(120))
        {
            let [w, h] = self.renderer.extent();
            let mode = if self.view == View::Normals {
                "Normals"
            } else if self.technique == Technique::BsdfOnly {
                "BSDF"
            } else {
                "Beauty"
            };
            let interval = delta.map_or_else(
                || "—".to_owned(),
                |d| format!("{:.1} ms", d.as_secs_f64() * 1e3),
            );
            let help = if self.light.is_some() && !self.scripted() {
                " · Drag light or use arrows · L resets light"
            } else {
                ""
            };
            self.window.set_title(&format!(
                "Lumen · {} · {w}×{h} · {} spp · {interval} · {mode}{help}",
                self.scene.name(),
                self.renderer.samples()
            ));
            self.last_title = Some(now);
        }
    }

    fn metadata(&self, args: &Args) -> GpuResult<Value> {
        let refresh = self
            .window
            .current_monitor()
            .and_then(|m| m.refresh_rate_millihertz());
        if refresh != self.initial_refresh {
            return Err("monitor refresh changed during the benchmark".into());
        }
        Ok(json!({
            "scene": self.scene.key(), "packed_triangles": self.renderer.triangle_count(),
            "light_motion": args.light_benchmark.map(|mode| match mode {
                LightBenchmark::Drag => "scripted-ceiling-drag",
                LightBenchmark::Stationary => "stationary",
            }),
            "internal_extent": self.renderer.extent(), "surface_extent": self.initial_surface,
            "window_scale_factor": self.initial_scale, "display_refresh_millihertz": refresh,
            "present_mode": format!("{:?}", self.surface.mode()),
            "surface_format": format!("{:?}", self.surface.format()),
            "present_latency_requested": 2, "requested_uncapped": true,
            "max_frames_in_flight": MAX_FRAMES_IN_FLIGHT,
            "keep_visible": args.keep_visible,
            "adapter": self.context.adapter.name, "backend": format!("{:?}", self.context.adapter.backend),
            "seed": args.seed, "bounce_cap": args.bounces, "integrator": "nee",
            "spp_per_moving_frame": 1, "workgroup_size": args.workgroup,
            "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        }))
    }
}

impl App {
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: impl std::fmt::Display) {
        eprintln!("Lumen: {error}");
        self.error = Some(error.to_string());
        event_loop.exit();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.active.is_none() {
            match Viewer::open(el, &self.args) {
                Ok(active) => {
                    self.exercise = self
                        .args
                        .verify_window
                        .clone()
                        .map(|output| Exercise::new(output, &active));
                    self.active = Some(active);
                }
                Err(error) => self.fail(el, error),
            }
        } else if let Some(viewer) = &mut self.active {
            viewer.last_frame = None;
            viewer.needs_present = true;
            viewer.window.request_redraw();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, window: WindowId, event: WindowEvent) {
        let Some(viewer) = &mut self.active else {
            return;
        };
        if viewer.window.id() != window {
            return;
        }
        if self.closing {
            return;
        }
        let result = match event {
            WindowEvent::CloseRequested => {
                viewer.end_pointer();
                self.closing = true;
                Ok(())
            }
            WindowEvent::RedrawRequested => viewer.draw(&self.args).map(|finished| {
                if finished {
                    self.closing = true;
                }
            }),
            WindowEvent::Resized(size) => viewer.resize(size),
            WindowEvent::ScaleFactorChanged { .. } => viewer.resize(viewer.window.inner_size()),
            WindowEvent::Occluded(value) => {
                if value {
                    viewer.end_pointer();
                }
                viewer.occluded = value;
                viewer.needs_present = true;
                viewer.last_frame = None;
                viewer.retry_at = None;
                Ok(())
            }
            WindowEvent::Focused(false) => {
                viewer.end_pointer();
                viewer.controls = Input::default();
                viewer.last_frame = None;
                Ok(())
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    if key == KeyCode::Escape && event.state == ElementState::Pressed {
                        viewer.end_pointer();
                        self.closing = true;
                        Ok(())
                    } else if !viewer.scripted() {
                        viewer.key(key, event.state, event.repeat, &self.args)
                    } else {
                        Ok(())
                    }
                } else {
                    Ok(())
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } if !viewer.scripted() => {
                if state == ElementState::Pressed {
                    viewer.press_pointer();
                } else {
                    viewer.end_pointer();
                }
                Ok(())
            }
            WindowEvent::CursorMoved { position, .. } if !viewer.scripted() => {
                viewer.move_pointer((position.x, position.y))
            }
            WindowEvent::CursorLeft { .. } => {
                viewer.end_pointer();
                viewer.controls.cursor = None;
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(error) = result {
            self.fail(el, error);
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(viewer) = &mut self.active else {
            return;
        };
        if self.closing {
            match viewer.frame_queue.pending(&viewer.context) {
                Ok(0) => el.exit(),
                Ok(_) => {
                    el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + COMPLETION_RETRY))
                }
                Err(error) => self.fail(el, error),
            }
            return;
        }
        if let Some(exercise) = &mut self.exercise {
            match exercise.update(viewer, &self.args) {
                Ok(true) => {
                    self.closing = true;
                    el.set_control_flow(ControlFlow::Poll);
                    return;
                }
                Ok(false) => {}
                Err(error) => {
                    self.fail(el, error);
                    return;
                }
            }
        }
        let wake = self.exercise.as_ref().map(Exercise::wake);
        let now = Instant::now();
        if let Some(retry) = viewer.retry_at.filter(|&retry| retry > now) {
            el.set_control_flow(ControlFlow::WaitUntil(
                wake.map_or(retry, |at| at.min(retry)),
            ));
        } else if (viewer.ready()
            && (viewer.needs_present || viewer.renderer.needs_sample() || viewer.controls.moving()))
            || viewer.scripted()
        {
            if !viewer.controls.moving() && !viewer.renderer.needs_sample() && !viewer.scripted() {
                viewer.last_frame = None;
            }
            viewer.window.request_redraw();
            el.set_control_flow(if viewer.benchmark.is_some() {
                ControlFlow::Poll
            } else {
                wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil)
            });
        } else {
            viewer.last_frame = None;
            el.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
        }
    }
}

fn main() -> GpuResult<()> {
    let args = Args::parse();
    if args.width == 0 || args.height == 0 || args.cap == 0 || args.seconds == 0 {
        return Err("width, height, cap and benchmark seconds must be positive".into());
    }
    if args.record.is_some() && args.cap < 121 {
        return Err("the prescribed capture requires an accumulation cap of at least 121".into());
    }
    if args.offscreen {
        return offscreen::run(args);
    }
    let el = EventLoop::new()?;
    let mut app = App {
        args,
        active: None,
        error: None,
        exercise: None,
        closing: false,
    };
    el.run_app(&mut app)?;
    if app.error.is_some() {
        // A failed device can block its driver while dropping a native queue.
        std::process::exit(1);
    }
    Ok(())
}
