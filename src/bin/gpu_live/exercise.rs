use std::path::PathBuf;
use std::time::{Duration, Instant};

use lumen::gpu::GpuResult;
use serde_json::{Value, json};
use winit::dpi::PhysicalSize;
use winit::event::ElementState;
use winit::keyboard::KeyCode;

use super::{Args, Viewer, measure::write_json};

pub struct Exercise {
    output: PathBuf,
    start: Instant,
    step: usize,
    initial_internal: [u32; 2],
    initial_surface: [u32; 2],
    evidence: Vec<Value>,
}

impl Exercise {
    pub fn new(output: PathBuf, viewer: &Viewer) -> Self {
        Self {
            output,
            start: Instant::now(),
            step: 0,
            initial_internal: viewer.renderer.extent(),
            initial_surface: viewer.surface.extent(),
            evidence: Vec::new(),
        }
    }

    pub fn update(&mut self, viewer: &mut Viewer, args: &Args) -> GpuResult<bool> {
        if self.start.elapsed() > Duration::from_secs(18) {
            return Err(format!("native window verify timed out at step {}", self.step).into());
        }
        let mut evidence = json!({
            "surface": viewer.surface.extent(),
            "internal": viewer.renderer.extent(),
            "samples": viewer.renderer.samples(),
        });
        let check = match self.step {
            0 if viewer.renderer.samples() >= 2 && viewer.ready() => {
                let [w, h] = self.initial_surface;
                let size =
                    PhysicalSize::new(w.saturating_sub(80).max(300), h.saturating_sub(48).max(200));
                if let Some(applied) = viewer.window.request_inner_size(size) {
                    viewer.resize(applied)?;
                }
                "stationary accumulation"
            }
            1 if viewer.surface.extent() != self.initial_surface => {
                if viewer.renderer.extent() != self.initial_internal
                    || viewer.renderer.samples() < 2
                {
                    return Err("surface-only resize altered the fixed film history".into());
                }
                let samples = viewer.renderer.samples();
                viewer.resize(PhysicalSize::new(0, 0))?;
                viewer.draw(args)?;
                if viewer.ready() || viewer.renderer.samples() != samples {
                    return Err("zero extent advanced the renderer".into());
                }
                viewer.resize(viewer.window.inner_size())?;
                evidence["simulated_zero_extent_preserved_spp"] = json!(samples);
                viewer.window.set_minimized(true);
                "physical resize and zero-extent guard"
            }
            2 if viewer.window.is_minimized() == Some(true) => {
                let samples = viewer.renderer.samples();
                viewer.draw(args)?;
                if viewer.ready() || viewer.renderer.samples() != samples {
                    return Err("minimized window advanced the renderer".into());
                }
                viewer.window.set_minimized(false);
                viewer.needs_present = true;
                "native minimize"
            }
            3 if viewer.ready() && !viewer.needs_present => {
                viewer
                    .surface
                    .recreate(&viewer.instance, &viewer.window, &viewer.context)?;
                viewer.needs_present = true;
                "native restore and submitted frame"
            }
            4 if viewer.ready() && !viewer.needs_present => {
                viewer.key(KeyCode::KeyT, ElementState::Pressed, false, args)?;
                if viewer.renderer.samples() != 0
                    || viewer.renderer.extent() == self.initial_internal
                {
                    return Err("internal extent change did not invalidate history".into());
                }
                "explicit surface recreation and submitted frame"
            }
            5 if viewer.renderer.samples() >= 2 => {
                viewer.key(KeyCode::Space, ElementState::Pressed, false, args)?;
                if viewer.renderer.samples() != 0 {
                    return Err("normals toggle did not invalidate history".into());
                }
                "internal resize and resumed history"
            }
            6 if viewer.renderer.samples() == 1 => "normals shows one sample",
            _ => return Ok(false),
        };
        evidence["check"] = json!(check);
        self.evidence.push(evidence);
        self.step += 1;
        if self.step == 7 {
            write_json(
                &self.output,
                &json!({
                    "adapter": viewer.context.adapter.name, "backend": format!("{:?}", viewer.context.adapter.backend),
                    "scale_factor": viewer.window.scale_factor(), "checks": self.evidence,
                }),
            )?;
            println!("Native window exercise passed: {}", self.output.display());
            return Ok(true);
        }
        Ok(false)
    }

    pub fn wake(&self) -> Instant {
        Instant::now() + Duration::from_millis(30)
    }
}
