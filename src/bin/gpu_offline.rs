use std::path::PathBuf;
use std::time::Instant;

use clap::{Parser, ValueEnum};
use lumen::assets::{SPONZA_OBJ, load_sponza};
use lumen::bvh::BuildMethod;
use lumen::camera::CameraPose;
use lumen::gpu::{GpuConfig, GpuContext, GpuResult, GpuTracer};
use lumen::integrator::Technique;
use lumen::motion::MotionPath;
use lumen::render::{ImageFormat, RenderSettings, View};
use lumen::scene::{StudioLight, studio_dial};

#[derive(Clone, Copy, Debug, ValueEnum)]
enum SceneId {
    Cornell,
    Sponza,
    StudioDial,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Softbox {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Integrator {
    Nee,
    Bsdf,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Builder {
    Median,
    Sah,
}

#[derive(Parser)]
#[command(
    version,
    about = "Render a linear path-traced still on a native wgpu adapter"
)]
struct Args {
    #[arg(long)]
    sentinel: bool,
    #[arg(long, value_enum, default_value = "cornell")]
    scene: SceneId,
    #[arg(long)]
    obj: Option<PathBuf>,
    /// Softbox position for studio-dial (defaults to left).
    #[arg(long, value_enum)]
    studio_light: Option<Softbox>,
    #[arg(long, default_value_t = 400)]
    width: u32,
    #[arg(long, default_value_t = 300)]
    height: u32,
    #[arg(long, default_value_t = 16)]
    spp: u32,
    #[arg(long, default_value_t = 42)]
    seed: u32,
    #[arg(long, default_value_t = 3)]
    bounces: u32,
    #[arg(long, value_enum, default_value = "nee")]
    integrator: Integrator,
    #[arg(long, value_enum, default_value = "beauty")]
    view: View,
    #[arg(long, value_enum, default_value = "sah")]
    bvh: Builder,
    /// Square workgroup size (8 or 16).
    #[arg(long, default_value_t = 8)]
    workgroup: u32,
    #[arg(long, default_value_t = 4)]
    samples_per_dispatch: u32,
    /// PNG, PPM or linear PFM. The extension selects the format.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Additional linear PFM from the same readback.
    #[arg(long)]
    linear_output: Option<PathBuf>,
    /// Camera pose in seconds along the versioned scene path.
    #[arg(long)]
    path_time: Option<f32>,
}

fn main() -> GpuResult<()> {
    let args = Args::parse();
    if args.sentinel {
        let context = pollster::block_on(GpuContext::request())?;
        context.verify_sentinel()?;
        println!(
            "gradient sentinel passed on {} ({:?})",
            context.adapter.name, context.adapter.backend
        );
        return Ok(());
    }
    if args.obj.is_some() && !matches!(args.scene, SceneId::Sponza) {
        return Err("--obj requires --scene sponza".into());
    }
    if args.studio_light.is_some() && !matches!(args.scene, SceneId::StudioDial) {
        return Err("--studio-light requires --scene studio-dial".into());
    }
    if args.path_time.is_some() && matches!(args.scene, SceneId::StudioDial) {
        return Err("studio-dial uses a fixed camera and has no motion path".into());
    }
    if args.width == 0 || args.height == 0 || args.spp == 0 {
        return Err("width, height and spp must be positive".into());
    }
    let settings = RenderSettings {
        width: args.width,
        height: args.height,
        spp: args.spp,
        seed: args.seed,
        bounce_cap: args.bounces,
        technique: match args.integrator {
            Integrator::Nee => Technique::NextEvent,
            Integrator::Bsdf => Technique::BsdfOnly,
        },
        view: args.view,
        count_rays: false,
    };
    let scene_name = match args.scene {
        SceneId::Cornell => "cornell",
        SceneId::Sponza => "sponza",
        SceneId::StudioDial => "studio-dial",
    };
    let softbox = args.studio_light.unwrap_or(Softbox::Left);
    let studio_setting = match softbox {
        Softbox::Left => "left",
        Softbox::Right => "right",
    };
    let output = args.output.unwrap_or_else(|| {
        if matches!(args.scene, SceneId::StudioDial) {
            PathBuf::from(format!("out/gpu-{scene_name}-{studio_setting}.png"))
        } else {
            PathBuf::from(format!("out/gpu-{scene_name}.png"))
        }
    });
    let format = ImageFormat::from_path(&output).ok_or("output must end in .png, .ppm or .pfm")?;
    if let Some(path) = &args.linear_output
        && (ImageFormat::from_path(path) != Some(ImageFormat::Pfm) || path == &output)
    {
        return Err("--linear-output requires a distinct .pfm path".into());
    }
    let import = Instant::now();
    let (scene, camera) = match args.scene {
        SceneId::Cornell => lumen::scene::cornell(settings.aspect())?,
        SceneId::Sponza => {
            let obj = args.obj.unwrap_or_else(|| PathBuf::from(SPONZA_OBJ));
            let (scene, camera, report) = load_sponza(&obj, settings.aspect())?;
            eprintln!("import={report:?}");
            (scene, camera)
        }
        SceneId::StudioDial => {
            eprintln!("studio_light={studio_setting}");
            let lighting = match softbox {
                Softbox::Left => StudioLight::Left,
                Softbox::Right => StudioLight::Right,
            };
            studio_dial(settings.aspect(), lighting)?
        }
    };
    let camera = if let Some(seconds) = args.path_time {
        if !seconds.is_finite() {
            return Err("path time must be finite".into());
        }
        MotionPath::load(scene_name)?
            .pose(CameraPose::from_camera(camera), seconds)
            .camera([settings.width, settings.height])?
    } else {
        camera
    };
    let import_seconds = import.elapsed().as_secs_f64();
    let setup = Instant::now();
    let context = pollster::block_on(GpuContext::request())?;
    let config = GpuConfig {
        workgroup_size: args.workgroup,
        samples_per_dispatch: args.samples_per_dispatch,
        builder: match args.bvh {
            Builder::Sah => BuildMethod::Sah,
            Builder::Median => BuildMethod::Median,
        },
    };
    let tracer = GpuTracer::prepare(&context, &scene, &camera, settings, config)?;
    let setup_time = setup.elapsed();
    eprintln!(
        "adapter={:?} backend={:?} device_type={:?} features={:?}",
        context.adapter.name,
        context.adapter.backend,
        context.adapter.device_type,
        context.device.features()
    );
    eprintln!("adapter_limits={:?}", context.adapter_limits);
    eprintln!("device_limits={:?}", context.device.limits());
    eprintln!(
        "buffer_bytes={:?} stack_capacity={}",
        tracer.buffer_bytes(),
        tracer.stack_capacity()
    );
    let rendered = tracer.render_offline(&context)?;
    let setup_seconds = (setup_time + rendered.staging_setup_time).as_secs_f64();
    let decode_seconds = rendered.decode_time.as_secs_f64();
    let gpu_seconds = rendered.gpu_time.map_or_else(
        || "unavailable".to_owned(),
        |d| format!("{:.6}", d.as_secs_f64()),
    );
    let encode = Instant::now();
    rendered.frame.write(&output, format)?;
    let encode_seconds = encode.elapsed().as_secs_f64();
    let linear_encode_seconds = if let Some(path) = args.linear_output {
        let encode = Instant::now();
        rendered.frame.write(&path, ImageFormat::Pfm)?;
        encode.elapsed().as_secs_f64()
    } else {
        0.0
    };
    eprintln!(
        "scene={scene_name} width={} height={} spp={} seed={} bounces={} view={:?} technique={:?} builder={:?} workgroup={} dispatch_spp={} dispatches={}",
        settings.width,
        settings.height,
        if matches!(settings.view, View::Normals | View::PrimitiveId) {
            1
        } else {
            settings.spp
        },
        settings.seed,
        settings.bounce_cap,
        settings.view,
        settings.technique,
        config.builder,
        config.workgroup_size,
        config.samples_per_dispatch,
        rendered.dispatches,
    );
    eprintln!(
        "import_seconds={import_seconds:.6} setup_seconds={setup_seconds:.6} render_seconds={:.6} gpu_seconds={gpu_seconds} decode_seconds={decode_seconds:.6} encode_seconds={encode_seconds:.6} linear_encode_seconds={linear_encode_seconds:.6}",
        rendered.render_time.as_secs_f64(),
    );
    eprintln!("output={}", output.display());
    Ok(())
}
