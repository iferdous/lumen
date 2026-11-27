use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use clap::ValueEnum;
use image::ImageEncoder;
use rayon::prelude::*;

use crate::camera::Camera;
use crate::integrator::{self, PathEvent, RayKind, Technique};
use crate::math::Vec3;
use crate::sampling::SampleRng;
use crate::scene::Scene;

type RenderResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum View {
    Beauty,
    DirectOnly,
    Normals,
    PrimitiveId,
}

impl View {
    pub(crate) fn traces_lighting(self) -> bool {
        matches!(self, Self::Beauty | Self::DirectOnly)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ImageFormat {
    Png,
    Ppm,
    Pfm,
}

impl ImageFormat {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Ppm => "ppm",
            Self::Pfm => "pfm",
        }
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => Some(Self::Png),
            "ppm" => Some(Self::Ppm),
            "pfm" => Some(Self::Pfm),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RenderSettings {
    pub width: u32,
    pub height: u32,
    pub spp: u32,
    pub seed: u32,
    pub bounce_cap: u32,
    pub technique: Technique,
    pub view: View,
    pub count_rays: bool,
}

impl RenderSettings {
    pub fn aspect(self) -> f32 {
        self.width as f32 / self.height as f32
    }

    pub(crate) fn pixels(self) -> RenderResult<usize> {
        if self.width == 0 || self.height == 0 || self.spp == 0 {
            return Err("width, height and spp must all be positive".into());
        }
        let count = self
            .width
            .checked_mul(self.height)
            .ok_or("too many pixels for 32-bit sample IDs")?;
        Ok(count as usize)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RayCounts {
    pub primary: u64,
    pub continuation: u64,
    pub visibility: u64,
}

impl RayCounts {
    fn observe(&mut self, event: PathEvent) {
        if let PathEvent::Ray { kind, .. } = event {
            match kind {
                RayKind::Primary => self.primary += 1,
                RayKind::Continuation => self.continuation += 1,
                RayKind::Visibility => self.visibility += 1,
            }
        }
    }

    fn combine(self, other: Self) -> Self {
        Self {
            primary: self.primary + other.primary,
            continuation: self.continuation + other.continuation,
            visibility: self.visibility + other.visibility,
        }
    }
}

pub struct CpuRenderer {
    pool: Option<rayon::ThreadPool>,
}

impl CpuRenderer {
    pub fn new(threads: usize) -> RenderResult<Self> {
        if threads == 0 {
            return Err("thread count must be positive".into());
        }
        let pool = if threads == 1 {
            None
        } else {
            Some(
                rayon::ThreadPoolBuilder::new()
                    .num_threads(threads)
                    .build()?,
            )
        };
        Ok(Self { pool })
    }

    pub fn render(
        &self,
        scene: &Scene,
        camera: &Camera,
        settings: RenderSettings,
    ) -> RenderResult<Frame> {
        let count = settings.pixels()?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(count)?;
        pixels.resize(count, Vec3::ZERO);
        let counts = if settings.count_rays {
            self.fill::<true>(scene, camera, settings, &mut pixels)
        } else {
            self.fill::<false>(scene, camera, settings, &mut pixels)
        };
        let mut frame = Frame::from_linear(settings, pixels)?;
        frame.ray_counts = settings.count_rays.then_some(counts);
        Ok(frame)
    }

    fn fill<const COUNT: bool>(
        &self,
        scene: &Scene,
        camera: &Camera,
        settings: RenderSettings,
        pixels: &mut [Vec3],
    ) -> RayCounts {
        let render_row = |(y, row): (usize, &mut [Vec3])| {
            let mut counts = RayCounts::default();
            for (x, pixel) in row.iter_mut().enumerate() {
                let spp = if settings.view.traces_lighting() {
                    settings.spp
                } else {
                    1
                };
                let mut sum = Vec3::ZERO;
                for sample in 0..spp {
                    sum += sample_pixel(
                        scene,
                        camera,
                        settings,
                        (x as u32, y as u32),
                        sample,
                        |event| {
                            if COUNT {
                                counts.observe(event);
                            }
                        },
                    );
                }
                *pixel = sum * (spp as f32).recip();
            }
            counts
        };
        let width = settings.width as usize;
        if let Some(pool) = &self.pool {
            pool.install(|| {
                pixels
                    .par_chunks_mut(width)
                    .enumerate()
                    .map(render_row)
                    .reduce(RayCounts::default, RayCounts::combine)
            })
        } else {
            pixels
                .chunks_mut(width)
                .enumerate()
                .map(render_row)
                .fold(RayCounts::default(), RayCounts::combine)
        }
    }
}

pub fn trace_pixel(
    scene: &Scene,
    camera: &Camera,
    settings: RenderSettings,
    pixel: (u32, u32),
    sample: u32,
    observe: impl FnMut(PathEvent),
) -> RenderResult<Vec3> {
    settings.pixels()?;
    let spp = if settings.view.traces_lighting() {
        settings.spp
    } else {
        1
    };
    if pixel.0 >= settings.width || pixel.1 >= settings.height || sample >= spp {
        return Err("trace pixel or sample is outside the selected render".into());
    }
    Ok(sample_pixel(
        scene, camera, settings, pixel, sample, observe,
    ))
}

fn sample_pixel(
    scene: &Scene,
    camera: &Camera,
    settings: RenderSettings,
    (x, y): (u32, u32),
    sample: u32,
    mut observe: impl FnMut(PathEvent),
) -> Vec3 {
    let mut rng = SampleRng::new(settings.seed, x + y * settings.width, sample);
    let (jitter_x, jitter_y) = if settings.view.traces_lighting() {
        (rng.uniform(), rng.uniform())
    } else {
        (0.5, 0.5)
    };
    let ray = camera.ray(
        (x as f32 + jitter_x) / settings.width as f32,
        (y as f32 + jitter_y) / settings.height as f32,
    );
    match settings.view {
        View::Beauty | View::DirectOnly => {
            let cap = if settings.view == View::DirectOnly {
                settings.bounce_cap.min(1)
            } else {
                settings.bounce_cap
            };
            integrator::trace(scene, ray, &mut rng, cap, settings.technique, observe)
        }
        View::Normals | View::PrimitiveId => {
            observe(PathEvent::Ray {
                bounce: 0,
                kind: RayKind::Primary,
                ray,
                t_max: f32::INFINITY,
            });
            let Some(hit) = scene.closest_hit(ray, 0.0, f32::INFINITY) else {
                observe(PathEvent::Miss {
                    bounce: 0,
                    contribution: Vec3::ZERO,
                });
                return Vec3::ZERO;
            };
            observe(PathEvent::Hit {
                bounce: 0,
                hit,
                throughput: Vec3::ONE,
            });
            if settings.view == View::Normals {
                (hit.geometry.geometric_normal + Vec3::ONE) * 0.5
            } else {
                let mut palette = SampleRng::new(0, hit.primitive_id as u32, 0);
                Vec3::new(palette.uniform(), palette.uniform(), palette.uniform()) * 0.85
                    + Vec3::splat(0.15)
            }
        }
    }
}

pub struct Frame {
    settings: RenderSettings,
    pixels: Vec<Vec3>,
    pub ray_counts: Option<RayCounts>,
}

impl Frame {
    pub fn from_linear(settings: RenderSettings, pixels: Vec<Vec3>) -> RenderResult<Self> {
        if pixels.len() != settings.pixels()? {
            return Err("pixel buffer length does not match the render extent".into());
        }
        if pixels.iter().any(|pixel| !pixel.is_finite()) {
            return Err("render produced non-finite radiance".into());
        }
        Ok(Self {
            settings,
            pixels,
            ray_counts: None,
        })
    }

    pub fn pixels(&self) -> &[Vec3] {
        &self.pixels
    }

    pub fn write(&self, path: &Path, format: ImageFormat) -> RenderResult<()> {
        if let Some(parent) = path.parent().filter(|path| !path.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let mut output = BufWriter::new(File::create(path)?);
        let RenderSettings {
            width,
            height,
            view,
            ..
        } = self.settings;
        match format {
            ImageFormat::Png => {
                image::codecs::png::PngEncoder::new(&mut output).write_image(
                    &self.rgb8(view),
                    width,
                    height,
                    image::ExtendedColorType::Rgb8,
                )?;
            }
            ImageFormat::Ppm => {
                write!(output, "P6\n{width} {height}\n255\n")?;
                output.write_all(&self.rgb8(view))?;
            }
            ImageFormat::Pfm => {
                // PFM stores little-endian linear RGB, scanlines bottom to top.
                write!(output, "PF\n{width} {height}\n-1.0\n")?;
                for row in self.pixels.chunks_exact(width as usize).rev() {
                    for pixel in row {
                        for channel in pixel.to_array() {
                            output.write_all(&channel.to_le_bytes())?;
                        }
                    }
                }
            }
        }
        output.flush()?;
        Ok(())
    }

    fn rgb8(&self, view: View) -> Vec<u8> {
        self.pixels
            .iter()
            .flat_map(|pixel| {
                pixel.to_array().map(|channel| {
                    let linear = if view.traces_lighting() {
                        reinhard(channel)
                    } else {
                        channel
                    };
                    (srgb_encode(linear) * 255.0).round() as u8
                })
            })
            .collect()
    }
}

// Stage 1 exposure is fixed at 1. Apply the display transform only after averaging.
fn reinhard(radiance: f32) -> f32 {
    let radiance = radiance.max(0.0);
    radiance / (1.0 + radiance)
}

fn srgb_encode(linear: f32) -> f32 {
    if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_curve_has_known_values() {
        assert_eq!(reinhard(0.0), 0.0);
        assert_eq!(reinhard(1.0), 0.5);
        assert_eq!(reinhard(3.0), 0.75);
        assert_eq!(srgb_encode(0.0), 0.0);
        assert!((srgb_encode(0.18) - 0.461_356_1).abs() < 1.0e-6);
        assert!((srgb_encode(1.0) - 1.0).abs() < 1.0e-6);
    }
}
