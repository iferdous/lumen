use std::path::PathBuf;

use lumen::gpu::{GpuContext, GpuResult};
use serde_json::{Value, json};

use super::measure::write_json;
use lumen::camera::CameraPose as Pose;
use lumen::motion::MotionPath;

const MOVING_FRAMES: u32 = 60;
const TOTAL_FRAMES: u32 = 180;
const LIGHT_LEAD_IN: u32 = 120;
const PLAYBACK_FPS: u32 = 24;

pub struct Capture {
    path: Option<MotionPath>,
    directory: PathBuf,
    staging: wgpu::Buffer,
    row: u32,
    extent: [u32; 2],
    bgra: bool,
    frames: Vec<Value>,
}

impl Capture {
    pub fn new(
        context: &GpuContext,
        directory: PathBuf,
        scene: &str,
        extent: [u32; 2],
        format: wgpu::TextureFormat,
    ) -> GpuResult<Self> {
        std::fs::create_dir_all(&directory)?;
        let row = (extent[0] * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let staging = context.staging("live capture", u64::from(row) * u64::from(extent[1]))?;
        Ok(Self {
            path: (scene != "cornell-playground")
                .then(|| MotionPath::load(scene))
                .transpose()?,
            directory,
            staging,
            row,
            extent,
            bgra: matches!(
                format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
            ),
            frames: Vec::new(),
        })
    }

    pub fn pose(&self, start: Pose) -> Pose {
        let index = (self.frames.len() as u32 + 1).min(MOVING_FRAMES);
        self.path.as_ref().map_or(start, |path| {
            path.pose(start, (index as f32 * 2.0) / PLAYBACK_FPS as f32)
        })
    }

    pub fn light_time(&self) -> Option<f32> {
        self.path.is_none().then(|| {
            let frame = (self.frames.len() as u32 + 1)
                .saturating_sub(LIGHT_LEAD_IN)
                .min(MOVING_FRAMES);
            -1.25 + (frame as f32 * 2.5) / MOVING_FRAMES as f32
        })
    }

    fn moving_start(&self) -> u32 {
        if self.path.is_none() {
            LIGHT_LEAD_IN
        } else {
            0
        }
    }

    pub fn complete(&self) -> bool {
        self.frames.len() == (TOTAL_FRAMES + self.moving_start()) as usize
    }

    pub fn copy(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
    ) -> GpuResult<()> {
        if [texture.width(), texture.height()] != self.extent {
            return Err("capture surface changed size".into());
        }
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.row),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        Ok(())
    }

    pub fn save(
        &mut self,
        context: &GpuContext,
        submitted: wgpu::SubmissionIndex,
        samples: u32,
        internal: [u32; 2],
    ) -> GpuResult<()> {
        let raw = context.read::<u8>(&self.staging, submitted)?;
        let [width, height] = self.extent;
        let mut rgb = Vec::with_capacity((width * height * 3) as usize);
        for line in raw.chunks_exact(self.row as usize) {
            for pixel in line[..(width * 4) as usize].chunks_exact(4) {
                if self.bgra {
                    rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
                } else {
                    rgb.extend_from_slice(&pixel[..3]);
                }
            }
        }
        let name = format!("frame-{:03}.png", self.frames.len());
        image::save_buffer(
            self.directory.join(&name),
            &rgb,
            width,
            height,
            image::ColorType::Rgb8,
        )?;
        self.frames
            .push(json!({"png": name, "spp": samples, "internal": internal}));
        if self.complete() {
            write_json(
                &self.directory.join("frames.json"),
                &json!({
                    "source": "native viewer surface copy after display pass",
                    "playback_fps": PLAYBACK_FPS, "moving_frames": MOVING_FRAMES,
                    "moving_start": self.moving_start(),
                    "subject": if self.path.is_none() { "light" } else { "camera" },
                    "surface_extent": self.extent, "frames": self.frames,
                }),
            )?;
        }
        Ok(())
    }
}
