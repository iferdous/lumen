use std::error::Error;
use std::path::PathBuf;
use std::time::Instant;

use clap::{Parser, ValueEnum};
use lumen::assets::{SPONZA_OBJ, load_sponza};
use lumen::bvh::BuildMethod;
use lumen::integrator::Technique;
use lumen::render::{CpuRenderer, ImageFormat, RenderSettings, View, trace_pixel};

#[derive(Clone, Copy, Debug, ValueEnum)]
enum SceneId {
    Cornell,
    Sponza,
}

impl SceneId {
    fn name(self) -> &'static str {
        match self {
            Self::Cornell => "cornell",
            Self::Sponza => "sponza",
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Traversal {
    BruteForce,
    Median,
    Sah,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Integrator {
    Nee,
    Bsdf,
}

impl Integrator {
    fn technique(self) -> Technique {
        match self {
            Self::Nee => Technique::NextEvent,
            Self::Bsdf => Technique::BsdfOnly,
        }
    }
}

#[derive(Debug, Parser)]
#[command(version, about = "Render a Lumen scene with the CPU reference tracer")]
struct Args {
    #[arg(long, value_enum, default_value = "cornell")]
    scene: SceneId,
    /// OBJ path for the Sponza scene. Defaults to the prepared McGuire asset.
    #[arg(long, requires = "scene")]
    obj: Option<PathBuf>,
    /// Defaults to brute force for Cornell and median BVH for Sponza.
    #[arg(long, value_enum)]
    traversal: Option<Traversal>,
    #[arg(long, default_value_t = 400, value_parser = clap::value_parser!(u32).range(1..))]
    width: u32,
    #[arg(long, default_value_t = 300, value_parser = clap::value_parser!(u32).range(1..))]
    height: u32,
    #[arg(long, default_value_t = 16, value_parser = clap::value_parser!(u32).range(1..))]
    spp: u32,
    #[arg(long, default_value_t = 42)]
    seed: u32,
    #[arg(long, default_value_t = 3)]
    bounces: u32,
    /// Number of CPU threads. Defaults to the available logical CPU count.
    #[arg(long)]
    threads: Option<usize>,
    #[arg(long, value_enum, default_value = "nee")]
    integrator: Integrator,
    #[arg(long, value_enum, default_value = "beauty")]
    view: View,
    /// Output image. The format is inferred from the extension when possible.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// PNG and PPM are display-encoded. PFM is untonemapped linear RGB.
    #[arg(long, value_enum)]
    format: Option<ImageFormat>,
    /// Trace just one pixel, with coordinates measured from the top-left.
    #[arg(long, num_args = 2, value_names = ["X", "Y"])]
    trace_pixel: Option<Vec<u32>>,
    /// Zero-based sample index for a pixel trace.
    #[arg(long, requires = "trace_pixel")]
    sample: Option<u32>,
    /// Count primary, continuation and visibility ray queries during the render.
    #[arg(long, conflicts_with = "trace_pixel")]
    count_rays: bool,
}

fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let args = Args::parse();
    let threads = args
        .threads
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from));
    if threads == 0 {
        return Err("thread count must be positive".into());
    }
    let settings = RenderSettings {
        width: args.width,
        height: args.height,
        spp: args.spp,
        seed: args.seed,
        bounce_cap: args.bounces,
        technique: args.integrator.technique(),
        view: args.view,
        count_rays: args.count_rays,
    };
    if args.obj.is_some() && !matches!(args.scene, SceneId::Sponza) {
        return Err("--obj requires --scene sponza".into());
    }
    let (mut scene, camera) = match args.scene {
        SceneId::Cornell => lumen::scene::cornell(settings.aspect())?,
        SceneId::Sponza => {
            let source = args.obj.unwrap_or_else(|| PathBuf::from(SPONZA_OBJ));
            let start = Instant::now();
            let (scene, camera, report) = load_sponza(&source, settings.aspect())?;
            eprintln!(
                "import_seconds={:.6} mesh_groups={} source_materials={} candidate_triangles={} loaded_triangles={} rejected_triangles={} fallback_triangles={}",
                start.elapsed().as_secs_f64(),
                report.mesh_groups,
                report.source_materials,
                report.candidate_triangles,
                report.loaded_triangles,
                report.rejected_triangles,
                report.fallback_triangles
            );
            (scene, camera)
        }
    };
    let traversal = args.traversal.unwrap_or(match args.scene {
        SceneId::Cornell => Traversal::BruteForce,
        SceneId::Sponza => Traversal::Median,
    });
    let method = match traversal {
        Traversal::BruteForce => None,
        Traversal::Median => Some(BuildMethod::Median),
        Traversal::Sah => Some(BuildMethod::Sah),
    };
    if let Some(method) = method {
        let start = Instant::now();
        let flat = scene.enable_bvh(method)?;
        let stats = flat.stats();
        eprintln!(
            "bvh_seconds={:.6} bvh_nodes={} bvh_leaves={} bvh_depth={} bvh_triangles={}",
            start.elapsed().as_secs_f64(),
            stats.nodes,
            stats.leaves,
            stats.max_depth,
            stats.triangles,
        );
    }
    if let Some(coordinates) = args.trace_pixel {
        let (x, y) = (coordinates[0], coordinates[1]);
        let sample = args.sample.unwrap_or(0);
        println!(
            "scene={} pixel=({x},{y}) sample={sample} seed={} technique={:?} view={:?} bounces={} traversal={traversal:?}",
            args.scene.name(),
            settings.seed,
            settings.technique,
            settings.view,
            settings.bounce_cap
        );
        let value = trace_pixel(&scene, &camera, settings, (x, y), sample, |event| {
            println!("{event:?}")
        })?;
        println!("linear_rgb={value:?}");
        return Ok(());
    }

    let format = match (args.format, args.output.as_deref()) {
        (Some(format), _) => format,
        (None, Some(path)) => ImageFormat::from_path(path)
            .ok_or("use --format or a .png, .ppm or .pfm output path")?,
        (None, None) => ImageFormat::Png,
    };
    let output = args.output.unwrap_or_else(|| {
        PathBuf::from(format!("out/{}.{}", args.scene.name(), format.extension()))
    });
    let renderer = CpuRenderer::new(threads)?;
    let render_start = Instant::now();
    let frame = renderer.render(&scene, &camera, settings)?;
    let render_seconds = render_start.elapsed().as_secs_f64();
    let encode_start = Instant::now();
    frame.write(&output, format)?;
    let encode_seconds = encode_start.elapsed().as_secs_f64();
    eprintln!(
        "scene={} width={} height={} spp={} seed={} bounces={} threads={} technique={:?} view={:?} counted={} traversal={traversal:?}",
        args.scene.name(),
        settings.width,
        settings.height,
        settings.spp,
        settings.seed,
        settings.bounce_cap,
        threads,
        settings.technique,
        settings.view,
        settings.count_rays,
    );
    eprintln!("render_seconds={render_seconds:.6} encode_seconds={encode_seconds:.6}");
    if let Some(counts) = frame.ray_counts {
        eprintln!(
            "primary={} continuation={} visibility={}",
            counts.primary, counts.continuation, counts.visibility
        );
    }
    eprintln!("output={}", output.display());
    Ok(())
}
