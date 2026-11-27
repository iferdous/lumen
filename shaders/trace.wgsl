const RAY_OFFSET: f32 = 1.0e-4;
const PI: f32 = 3.141592653589793;
const TAU: f32 = 6.283185307179586;
const DIFFUSE: u32 = 0u;
const MIRROR: u32 = 1u;
const EMISSIVE: u32 = 2u;
const NEE: u32 = 0u;
const BEAUTY: u32 = 0u;
const DIRECT_ONLY: u32 = 1u;
const NORMALS: u32 = 2u;

fn pcg_step(state: u32) -> u32 {
    return state * 747796405u + 2891336453u;
}
fn pcg_permute(state: u32) -> u32 {
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}
fn pcg_hash(value: u32) -> u32 {
    return pcg_permute(pcg_step(value));
}
fn sample_seed(seed: u32, pixel: u32, index: u32) -> u32 {
    return pcg_hash(pcg_hash(pcg_hash(seed) ^ pixel) ^ index);
}
fn next_u32(state: ptr<function, u32>) -> u32 {
    *state = pcg_step(*state);
    return pcg_permute(*state);
}
fn uniform_sample(state: ptr<function, u32>) -> f32 {
    return f32(next_u32(state) >> 8u) * (1.0 / 16777216.0);
}

fn camera_ray(u: f32, v: f32) -> Ray {
    let direction = params.forward.xyz + params.horizontal.xyz * (2.0 * u - 1.0)
        + params.vertical.xyz * (1.0 - 2.0 * v);
    return Ray(params.origin.xyz, direction * (1.0 / sqrt(dot3(direction, direction))));
}

fn cosine_direction(normal: vec3<f32>, radius_sample: f32, angle_sample: f32) -> vec3<f32> {
    let radius = sqrt(radius_sample);
    let angle = TAU * angle_sample;
    let z = sqrt(1.0 - radius_sample);
    let sign = sign_bit(normal.z);
    let a = -1.0 / (sign + normal.z);
    let b = normal.x * normal.y * a;
    let tangent = vec3<f32>(1.0 + sign * normal.x * normal.x * a, sign * b, -sign * normal.x);
    let bitangent = vec3<f32>(b, sign + normal.y * normal.y * a, -normal.y);
    return tangent * (radius * cos(angle)) + bitangent * (radius * sin(angle)) + normal * z;
}

fn ray_origin(point: vec3<f32>, normal: vec3<f32>, direction: vec3<f32>) -> vec3<f32> {
    return point + normal * (sign_bit(dot3(normal, direction)) * RAY_OFFSET);
}

struct LightContribution {
    rgb: vec3<f32>,
    visible: bool,
}

fn direct_sample(
    point: vec3<f32>, normal: vec3<f32>, weighted_albedo: vec3<f32>, u: f32, v: f32
) -> LightContribution {
    let source = params.light_origin_area.xyz + params.light_u.xyz * u + params.light_v.xyz * v;
    let delta = source - point;
    let distance_squared = dot3(delta, delta);
    let direction = delta * (1.0 / sqrt(distance_squared));
    let receiver_cosine = dot3(normal, direction);
    let emitter_cosine = dot3(params.light_normal.xyz, -direction);
    if !(receiver_cosine > 0.0 && emitter_cosine > 0.0) {
        return LightContribution(vec3<f32>(0.0), false);
    }
    let pdf = distance_squared / (params.light_origin_area.w * emitter_cosine);
    let origin = ray_origin(point, normal, direction);
    let shadow_delta = source - origin;
    let distance = sqrt(dot3(shadow_delta, shadow_delta));
    if distance > RAY_OFFSET {
        let shadow = Ray(origin, shadow_delta * (1.0 / distance));
        if trace_bvh(shadow, 0.0, distance - RAY_OFFSET, true).id == MISS_ID {
            return LightContribution(weighted_albedo * params.light_value.xyz * (receiver_cosine / (PI * pdf)), true);
        }
    }
    return LightContribution(vec3<f32>(0.0), false);
}

fn background(direction: vec3<f32>) -> vec3<f32> {
    if params.flags.z == 0u {
        return params.horizon.xyz;
    }
    let up = clamp(direction.y, 0.0, 1.0);
    return params.horizon.xyz * (1.0 - up) + params.zenith.xyz * up;
}

fn trace_sample(initial_ray: Ray, rng: ptr<function, u32>, cap: u32) -> vec3<f32> {
    var ray = initial_ray;
    var radiance = vec3<f32>(0.0);
    var throughput = vec3<f32>(1.0);
    var previous_diffuse = false;
    for (var bounce = 0u; bounce <= cap; bounce++) {
        let hit = trace_bvh(ray, 0.0, MISS_T, false);
        if hit.id == MISS_ID {
            radiance += throughput * background(ray.direction);
            break;
        }
        let point = ray.origin + ray.direction * hit.t;
        let geometric = geometric_normal(hit, point);
        let front = dot3(ray.direction, geometric) < 0.0;
        let material_id = hit_material(hit);
        if material_id >= params.counts.z {
            atomicOr(&diagnostics, BAD_INDEX);
            return radiance;
        }
        let material = materials[material_id];
        if material.kind == EMISSIVE {
            let sampled = params.technique == NEE && previous_diffuse && params.flags.y != 0u
                && hit.id >= params.flags.x;
            if front && !sampled {
                radiance += throughput * material.value;
            }
            break;
        }
        if bounce == cap {
            break;
        }
        let normal = select(-geometric, geometric, front);
        var direction: vec3<f32>;
        throughput *= material.value;
        if material.kind == DIFFUSE {
            if params.technique == NEE && params.flags.y != 0u {
                let u = uniform_sample(rng);
                let v = uniform_sample(rng);
                radiance += direct_sample(point, normal, throughput, u, v).rgb;
            }
            if params.technique == NEE && bounce + 1u == cap && params.flags.w == 0u {
                break;
            }
            let radius = uniform_sample(rng);
            let angle = uniform_sample(rng);
            direction = cosine_direction(normal, radius, angle);
            previous_diffuse = true;
        } else if material.kind == MIRROR {
            direction = ray.direction - normal * (2.0 * dot3(ray.direction, normal));
            previous_diffuse = false;
        } else {
            atomicOr(&diagnostics, BAD_INDEX);
            return radiance;
        }
        ray = Ray(ray_origin(point, normal, direction), direction);
    }
    return radiance;
}

fn inspect_primary(ray: Ray) -> vec3<f32> {
    let hit = trace_bvh(ray, 0.0, MISS_T, false);
    if hit.id == MISS_ID {
        return vec3<f32>(0.0);
    }
    if params.view == NORMALS {
        return (geometric_normal(hit, ray.origin + ray.direction * hit.t) + vec3<f32>(1.0)) * 0.5;
    }
    var palette = sample_seed(0u, hit.id, 0u);
    let red = uniform_sample(&palette);
    let green = uniform_sample(&palette);
    let blue = uniform_sample(&palette);
    return vec3<f32>(red, green, blue) * 0.85 + vec3<f32>(0.15);
}
