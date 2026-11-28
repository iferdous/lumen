use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use lumen::gpu::{GpuContext, GpuResult};
use lumen::math::Vec3;
use serde_json::{Value, json};

use super::input::{Pose, UP};

const PATHS: &str = include_str!("../../../benchmarks/paths/native-v1.json");
const QUERY_BYTES: u64 = 16;
const QUERY_SLOTS: usize = 2;

pub struct MotionPath {
    cycle: f32,
    translation: Vec3,
    yaw: f32,
    pitch: f32,
}

impl MotionPath {
    pub fn load(scene: &str) -> GpuResult<Self> {
        let source: Value = serde_json::from_str(PATHS)?;
        let setting = |key: &str| -> GpuResult<f32> {
            let value = source[scene][key]
                .as_f64()
                .ok_or_else(|| format!("path missing {scene}.{key}"))?;
            Ok(value as f32)
        };
        Ok(Self {
            cycle: setting("cycle_seconds")?,
            translation: Vec3::new(
                setting("lateral_metres")?,
                setting("vertical_metres")?,
                setting("forward_metres")?,
            ),
            yaw: setting("yaw_degrees")?.to_radians(),
            pitch: setting("pitch_degrees")?.to_radians(),
        })
    }

    pub fn pose(&self, start: Pose, seconds: f32) -> Pose {
        let turn = seconds / self.cycle * std::f32::consts::TAU;
        let forward = start.horizontal();
        let right = forward.cross(UP);
        let offset = right * (self.translation.x * turn.sin())
            + UP * (self.translation.y * (2.0 * turn).sin())
            + forward * (self.translation.z * (1.0 - turn.cos()) * 0.5);
        Pose {
            eye: start.eye + offset,
            yaw: start.yaw + self.yaw * turn.sin(),
            pitch: start.pitch + self.pitch * (2.0 * turn).sin(),
            ..start
        }
    }
}

struct TimingSlot {
    query: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    staging: wgpu::Buffer,
    pending: Option<(usize, Receiver<Result<(), wgpu::BufferAsyncError>>)>,
}

impl TimingSlot {
    fn new(device: &wgpu::Device) -> Self {
        let query = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("live compute timings"),
            ty: wgpu::QueryType::Timestamp,
            count: 2,
        });
        let buffer = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: QUERY_BYTES,
                usage,
                mapped_at_creation: false,
            })
        };
        Self {
            query,
            resolve: buffer(
                "timing resolve",
                wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            ),
            staging: buffer(
                "timing staging",
                wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            ),
            pending: None,
        }
    }

    fn collect(&mut self, nanoseconds_per_tick: f64) -> GpuResult<Option<(usize, f64)>> {
        let Some((index, receiver)) = &self.pending else {
            return Ok(None);
        };
        match receiver.try_recv() {
            Ok(result) => result?,
            Err(mpsc::TryRecvError::Empty) => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        let map = self.staging.slice(..).get_mapped_range()?;
        let ticks = |offset| u64::from_le_bytes(map[offset..offset + 8].try_into().unwrap());
        let value = ticks(8)
            .checked_sub(ticks(0))
            .filter(|&t| t != 0)
            .map(|delta| (*index, delta as f64 * nanoseconds_per_tick / 1e6));
        drop(map);
        self.staging.unmap();
        self.pending = None;
        Ok(value)
    }
}

pub struct Benchmark {
    output: PathBuf,
    warmup: Duration,
    duration: Duration,
    start: Option<Instant>,
    pub path: MotionPath,
    slots: Vec<TimingSlot>,
    raw: Vec<(f64, Option<f64>)>,
    skipped: Vec<(f64, &'static str)>,
}

impl Benchmark {
    pub fn new(
        output: PathBuf,
        seconds: u64,
        warmup: u64,
        scene: &str,
        context: &GpuContext,
    ) -> GpuResult<Self> {
        let slots = if context
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            (0..QUERY_SLOTS)
                .map(|_| TimingSlot::new(&context.device))
                .collect()
        } else {
            Vec::new()
        };
        Ok(Self {
            output,
            duration: Duration::from_secs(seconds),
            warmup: Duration::from_secs(warmup),
            start: None,
            path: MotionPath::load(scene)?,
            slots,
            raw: Vec::new(),
            skipped: Vec::new(),
        })
    }

    pub fn elapsed(&mut self, now: Instant) -> f32 {
        now.saturating_duration_since(*self.start.get_or_insert(now))
            .as_secs_f32()
    }

    pub fn path_time(&mut self, now: Instant) -> f32 {
        self.elapsed(now) - self.warmup.as_secs_f32()
    }

    pub fn complete(&self, now: Instant) -> bool {
        self.start
            .is_some_and(|start| now - start >= self.warmup + self.duration)
    }

    pub fn collect(&mut self, context: &GpuContext) -> GpuResult<()> {
        let period = f64::from(context.queue.get_timestamp_period());
        for slot in &mut self.slots {
            if let Some((index, ms)) = slot.collect(period)? {
                self.raw[index].1 = Some(ms);
            }
        }
        Ok(())
    }

    /// Timestamp sampling never blocks draws. A saturated ring leaves that frame's GPU time empty.
    pub fn reserve(&mut self, context: &GpuContext, now: Instant) -> GpuResult<Option<usize>> {
        self.collect(context)?;
        if self.path_time(now) >= 0.0 {
            return Ok(self.slots.iter().position(|slot| slot.pending.is_none()));
        }
        Ok(None)
    }

    pub fn timestamps(&self, index: usize) -> wgpu::ComputePassTimestampWrites<'_> {
        wgpu::ComputePassTimestampWrites {
            query_set: &self.slots[index].query,
            beginning_of_pass_write_index: Some(0),
            end_of_pass_write_index: Some(1),
        }
    }

    pub fn resolve(&self, index: usize, encoder: &mut wgpu::CommandEncoder) {
        let slot = &self.slots[index];
        encoder.resolve_query_set(&slot.query, 0..2, &slot.resolve, 0);
        encoder.copy_buffer_to_buffer(&slot.resolve, 0, &slot.staging, 0, QUERY_BYTES);
    }

    pub fn presented(&mut self, now: Instant, started: Instant, slot: Option<usize>) {
        let from = self.start.unwrap() + self.warmup;
        if started < from {
            return;
        }
        if let Some(slot) = slot {
            let slot = &mut self.slots[slot];
            let (send, recv) = mpsc::sync_channel(1);
            slot.staging
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    let _ = send.send(result);
                });
            slot.pending = Some((self.raw.len(), recv));
        }
        self.raw.push(((now - from).as_secs_f64() * 1e3, None));
    }

    pub fn skipped(&mut self, now: Instant, reason: &'static str) {
        if let Some(start) = self.start {
            self.skipped.push(((now - start).as_secs_f64(), reason));
        }
    }

    pub fn finish(&mut self, context: &GpuContext, mut metadata: Value) -> GpuResult<()> {
        context.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(10)),
        })?;
        context.check_failure()?;
        self.collect(context)?;
        if self.raw.len() < 2 {
            return Err("benchmark produced fewer than two measured frames".into());
        }
        let intervals: Vec<_> = self
            .raw
            .windows(2)
            .map(|record| record[1].0 - record[0].0)
            .collect();
        let gpu: Vec<_> = self.raw.iter().filter_map(|record| record.1).collect();
        let (median, p95) = percentiles(&intervals).unwrap();
        metadata["camera_path"] = serde_json::from_str(PATHS)?;
        metadata["warmup_seconds"] = json!(self.warmup.as_secs());
        metadata["measurement_seconds"] = json!(self.duration.as_secs());
        metadata["frame_count"] = json!(self.raw.len());
        metadata["median_ms"] = json!(median);
        metadata["p95_ms"] = json!(p95);
        metadata["fps_from_median"] = json!(1000.0 / median);
        metadata["gpu_compute_ms_median_p95"] = json!(percentiles(&gpu));
        metadata["gpu_timestamp_count"] = json!(gpu.len());
        metadata["frame_columns"] = json!(["present_return_elapsed_ms", "gpu_compute_ms"]);
        metadata["frames"] = json!(self.raw);
        metadata["skipped_columns"] = json!(["elapsed_seconds_including_warmup", "reason"]);
        metadata["skipped"] = json!(self.skipped);
        write_json(&self.output, &metadata)?;
        println!(
            "{} frames, median {:.3} ms ({:.1} FPS), p95 {:.3} ms; {} GPU timestamps; {}",
            self.raw.len(),
            median,
            1000.0 / median,
            p95,
            gpu.len(),
            self.output.display()
        );
        Ok(())
    }
}

pub fn write_json(path: &Path, data: &Value) -> GpuResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::File::create(path)?;
    serde_json::to_writer_pretty(std::io::BufWriter::new(file), data)?;
    Ok(())
}

fn percentiles(numbers: &[f64]) -> Option<(f64, f64)> {
    if numbers.is_empty() {
        return None;
    }
    let mut ordered = numbers.to_vec();
    ordered.sort_unstable_by(f64::total_cmp);
    let count = ordered.len();
    let median = (ordered[(count - 1) / 2] + ordered[count / 2]) * 0.5;
    let p95 = ordered[(count * 95).div_ceil(100) - 1];
    Some((median, p95))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_paths_are_periodic_with_nonzero_motion() -> GpuResult<()> {
        let start = Pose {
            eye: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            fov: 50.0,
        };
        for scene in ["cornell", "sponza"] {
            let path = MotionPath::load(scene)?;
            assert_eq!(path.pose(start, 0.0), start);
            assert!((path.pose(start, 60.0).eye - start.eye).length() < 1e-5);
            assert_ne!(path.pose(start, 1.0), start);
        }
        Ok(())
    }

    #[test]
    fn reports_median_and_nearest_rank_p95() {
        assert_eq!(percentiles(&[5.0, 1.0, 7.0, 3.0]), Some((4.0, 7.0)));
        assert_eq!(percentiles(&[]), None);
    }
}
