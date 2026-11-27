@group(0) @binding(0) var<storage, read> linear_pixels: array<vec4<f32>>;
@group(0) @binding(1) var<uniform> display: vec4<u32>; // width, height, tone-map flag
override MANUAL_SRGB: u32 = 0u;

@vertex
fn fullscreen(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0)
    );
    return vec4<f32>(corners[index], 0.0, 1.0);
}

fn srgb(linear: vec3<f32>) -> vec3<f32> {
    return select(
        1.055 * pow(linear, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055),
        12.92 * linear,
        linear <= vec3<f32>(0.0031308),
    );
}

@fragment
fn present(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let xy = min(vec2<u32>(position.xy), display.xy - vec2<u32>(1u));
    let pixel = linear_pixels[xy.y * display.x + xy.x];
    var rgb = max(pixel.rgb / max(pixel.w, 1.0), vec3<f32>(0.0));
    if display.z != 0u {
        rgb /= vec3<f32>(1.0) + rgb;
    }
    // The attachment performs the transfer when its format is sRGB.
    if MANUAL_SRGB != 0u {
        rgb = srgb(rgb);
    }
    return vec4<f32>(rgb, 1.0);
}
