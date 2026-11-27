use lumen::gpu::{GpuContext, GpuResult};

fn main() -> GpuResult<()> {
    let context = pollster::block_on(GpuContext::request())?;
    context.verify_sentinel()?;
    println!(
        "gradient sentinel passed on {} ({:?})",
        context.adapter.name, context.adapter.backend
    );
    Ok(())
}
