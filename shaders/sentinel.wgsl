@group(0) @binding(0) var<uniform> extent: vec4<u32>;
@group(0) @binding(1) var<storage, read_write> pixels: array<vec4<f32>>;

@compute @workgroup_size(8, 8)
fn gradient(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= extent.x || id.y >= extent.y {
        return;
    }
    let index = id.y * extent.x + id.x;
    pixels[index] = vec4<f32>(f32(id.x), f32(id.y), f32(index), 1.0);
}
