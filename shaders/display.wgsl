@group(0) @binding(0) var<storage, read> linear_pixels: array<vec4<f32>>;
@group(0) @binding(1) var<uniform> display: vec4<u32>; // width, height, tone-map flag, exposure bits
override MANUAL_SRGB: u32 = 0u;

struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) film: vec2<f32>,
}

@vertex
fn fullscreen(@builtin(vertex_index) index: u32) -> Vertex {
    let corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0)
    );
    let corner = corners[index];
    return Vertex(vec4<f32>(corner, 0.0, 1.0), corner * vec2<f32>(0.5, -0.5) + 0.5);
}

fn srgb(linear: vec3<f32>) -> vec3<f32> {
    return select(
        1.055 * pow(linear, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055),
        12.92 * linear,
        linear <= vec3<f32>(0.0031308),
    );
}

@fragment
fn present(@location(0) film: vec2<f32>) -> @location(0) vec4<f32> {
    let xy = min(vec2<u32>(film * vec2<f32>(display.xy)), display.xy - vec2<u32>(1u));
    let pixel = linear_pixels[xy.y * display.x + xy.x];
    var rgb = max(pixel.rgb / max(pixel.w, 1.0), vec3<f32>(0.0));
    if display.z != 0u {
        rgb *= bitcast<f32>(display.w);
        rgb /= vec3<f32>(1.0) + rgb;
    }
    // The attachment performs the transfer when its format is sRGB.
    if MANUAL_SRGB != 0u {
        rgb = srgb(rgb);
    }
    return vec4<f32>(rgb, 1.0);
}
