override GROUP_SIZE: u32 = 8u;

// A pixel owns its full linear sum and exact integer-representable sample count.
@compute @workgroup_size(GROUP_SIZE, GROUP_SIZE)
fn accumulate(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.extent.x || id.y >= params.extent.y {
        return;
    }
    let index = id.y * params.extent.x + id.x;
    let previous = accum[index];
    let begin = u32(previous.w);
    let end = min(params.target_spp, begin + params.dispatch_spp);
    var sum = previous.rgb;
    let base = vec2<f32>(id.xy);
    for (var s = begin; s < end; s++) {
        if params.view == BEAUTY || params.view == DIRECT_ONLY {
            var rng = sample_seed(params.seed, index, s);
            let dx = uniform_sample(&rng);
            let dy = uniform_sample(&rng);
            let uv = (base + vec2<f32>(dx, dy)) / vec2<f32>(params.extent);
            let cap = select(params.bounce_cap, min(params.bounce_cap, 1u), params.view == DIRECT_ONLY);
            sum += trace_sample(camera_ray(uv.x, uv.y), &rng, cap);
        } else {
            let uv = (base + vec2<f32>(0.5)) / vec2<f32>(params.extent);
            sum += inspect_primary(camera_ray(uv.x, uv.y));
        }
    }
    if !finite3(sum) {
        atomicOr(&diagnostics, NON_FINITE);
    }
    accum[index] = vec4<f32>(sum, f32(end));
}
