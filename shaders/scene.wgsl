// Storage offsets follow WGSL vec3 alignment and size, as tested on the host.
struct Node {
    lo: vec3<f32>,
    first: u32,
    hi: vec3<f32>,
    second_or_leaf: u32,
}
struct Triangle {
    origin: vec3<f32>,
    primitive_id: u32,
    edge_u: vec3<f32>,
    material_id: u32,
    edge_v: vec3<f32>,
    parallel_epsilon: f32,
    area_normal: vec3<f32>,
    reserved0: u32,
    normal: vec3<f32>,
    reserved1: u32,
}
struct Material {
    value: vec3<f32>,
    kind: u32,
}
struct Sphere {
    center: vec3<f32>,
    radius: f32,
    ids: vec4<u32>,
}

struct Params {
    origin: vec4<f32>,
    forward: vec4<f32>,
    horizontal: vec4<f32>,
    vertical: vec4<f32>,
    extent: vec2<u32>,
    target_spp: u32,
    dispatch_spp: u32,
    seed: u32,
    bounce_cap: u32,
    technique: u32,
    view: u32,
    counts: vec4<u32>,  // nodes, triangles, materials, spheres
    flags: vec4<u32>,   // first emitter ID, emitter kind (none, triangles, runtime), sky kind, unsampled radiance
    horizon: vec4<f32>,
    zenith: vec4<f32>,
    light_origin_area: vec4<f32>,
    light_u: vec4<f32>,
    light_v: vec4<f32>,
    light_normal: vec4<f32>,
    light_value: vec4<f32>,
}
@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> nodes: array<Node>;
@group(0) @binding(2) var<storage, read> triangles: array<Triangle>;
@group(0) @binding(3) var<storage, read> materials: array<Material>;
@group(0) @binding(4) var<storage, read> spheres: array<Sphere>;
@group(0) @binding(5) var<storage, read_write> accum: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read_write> diagnostics: atomic<u32>;

const MISS_ID: u32 = 0xffffffffu;
const MISS_T: f32 = 3.402823466e38;
const LEAF_BIT: u32 = 0x80000000u;
const STACK_CAPACITY: u32 = __STACK_CAPACITY__u;
const BAD_INDEX: u32 = 1u;
const STACK_OVERFLOW: u32 = 2u;
const NON_FINITE: u32 = 4u;

struct Ray {
    origin: vec3<f32>,
    direction: vec3<f32>,
}
struct Hit {
    t: f32,
    id: u32,
    slot: u32,
    sphere: bool,
}
struct Pending {
    node: u32,
    entry: f32,
}

fn dot3(a: vec3<f32>, b: vec3<f32>) -> f32 {
    return fma(a.x, b.x, fma(a.y, b.y, a.z * b.z));
}

fn finite3(value: vec3<f32>) -> bool {
    let bits = bitcast<vec3<u32>>(value);
    return !any((bits & vec3<u32>(0x7f800000u)) == vec3<u32>(0x7f800000u));
}

fn sign_bit(value: f32) -> f32 {
    return bitcast<f32>(0x3f800000u | (bitcast<u32>(value) & 0x80000000u));
}

fn box_entry(node: Node, ray: Ray, inverse: vec3<f32>, lower: f32, upper: f32) -> f32 {
    let parallel = ray.direction == vec3<f32>(0.0);
    if any(parallel & ((ray.origin < node.lo) | (ray.origin > node.hi))) {
        return MISS_T;
    }
    let a = (node.lo - ray.origin) * inverse;
    let b = (node.hi - ray.origin) * inverse;
    let lo = select(min(a, b), vec3<f32>(-MISS_T), parallel);
    let hi = select(max(a, b), vec3<f32>(MISS_T), parallel);
    let entry = max(lower, max(lo.x, max(lo.y, lo.z)));
    let exit = min(upper, min(hi.x, min(hi.y, hi.z)));
    return select(MISS_T, entry, entry <= exit);
}

fn triangle_t(tri: Triangle, ray: Ray, lower: f32, upper: f32) -> f32 {
    // Match the host's precomputed, two-sided Möller–Trumbore interval.
    let determinant = -dot3(ray.direction, tri.area_normal);
    let abs_det = abs(determinant);
    if abs_det <= tri.parallel_epsilon {
        return MISS_T;
    }
    let sign = sign_bit(determinant);
    let relative = ray.origin - tri.origin;
    let t_scaled = dot3(relative, tri.area_normal) * sign;
    let upper_scaled = upper * abs_det;
    if (lower == 0.0 && t_scaled <= 0.0)
        || t_scaled > upper_scaled + abs(upper_scaled) * 1.1920928955078125e-7 {
        return MISS_T;
    }
    let u = dot3(relative, cross(ray.direction, tri.edge_v)) * sign;
    if u < 0.0 || u > abs_det {
        return MISS_T;
    }
    let v = dot3(ray.direction, cross(relative, tri.edge_u)) * sign;
    if v < 0.0 || u + v > abs_det {
        return MISS_T;
    }
    let t = t_scaled / abs_det;
    return select(MISS_T, t, lower < t && t <= upper);
}

fn sphere_t(sphere: Sphere, ray: Ray, lower: f32, upper: f32) -> f32 {
    let relative = ray.origin - sphere.center;
    let a = dot3(ray.direction, ray.direction);
    let half_b = dot3(relative, ray.direction);
    let c = dot3(relative, relative) - sphere.radius * sphere.radius;
    let discriminant = half_b * half_b - a * c;
    if discriminant < 0.0 || a <= 0.0 {
        return MISS_T;
    }
    let q = -half_b - sqrt(discriminant) * sign_bit(half_b);
    let first = q / a;
    var second = first;
    if q != 0.0 {
        second = c / q;
    }
    let near_t = min(first, second);
    let far_t = max(first, second);
    if lower < near_t && near_t <= upper {
        return near_t;
    }
    return select(MISS_T, far_t, lower < far_t && far_t <= upper);
}

fn runtime_light_t(ray: Ray, lower: f32, upper: f32) -> f32 {
    let normal = params.light_normal.xyz;
    let cosine = dot3(normal, ray.direction);
    if abs(cosine) <= 1e-8 {
        return MISS_T;
    }
    let origin = params.light_origin_area.xyz;
    let t = dot3(origin - ray.origin, normal) / cosine;
    if !(lower < t && t <= upper) {
        return MISS_T;
    }
    let relative = (ray.origin - origin) + t * ray.direction;
    let u_area = dot3(cross(relative, params.light_v.xyz), normal);
    let v_area = dot3(cross(params.light_u.xyz, relative), normal);
    let area = params.light_origin_area.w;
    return select(MISS_T, t, u_area >= 0.0 && u_area <= area && v_area >= 0.0 && v_area <= area);
}

fn trace_bvh(ray: Ray, lower: f32, maximum: f32, any_hit: bool) -> Hit {
    var best = Hit(maximum, MISS_ID, 0u, false);
    if params.flags.y == 2u {
        let t = runtime_light_t(ray, lower, maximum);
        if t != MISS_T {
            best = Hit(t, params.flags.x, 0u, false);
            if any_hit {
                return best;
            }
        }
    }
    for (var i = 0u; i < params.counts.w; i++) {
        let ball = spheres[i];
        let t = sphere_t(ball, ray, lower, best.t);
        if t != MISS_T && (t < best.t || ball.ids.x < best.id) {
            best = Hit(t, ball.ids.x, i, true);
            if any_hit {
                return best;
            }
        }
    }
    if params.counts.x == 0u {
        return best;
    }

    // The parallel-axis mask handles both signs of zero without a 0 * inf.
    let direction = select(ray.direction, vec3<f32>(1.0), ray.direction == vec3<f32>(0.0));
    let inverse = vec3<f32>(1.0) / direction;
    var entry = box_entry(nodes[0], ray, inverse, lower, best.t);
    if entry == MISS_T {
        return best;
    }
    var index = 0u;
    var pending = 0u;
    var stack: array<Pending, STACK_CAPACITY>;
    loop {
        if entry <= best.t {
            let node = nodes[index];
            if (node.second_or_leaf & LEAF_BIT) != 0u {
                let count = node.second_or_leaf & ~LEAF_BIT;
                if node.first > params.counts.y || count > params.counts.y - node.first {
                    atomicOr(&diagnostics, BAD_INDEX);
                    return best;
                }
                for (var i = node.first; i < node.first + count; i++) {
                    let tri = triangles[i];
                    let t = triangle_t(tri, ray, lower, best.t);
                    if t != MISS_T && (t < best.t || tri.primitive_id < best.id) {
                        best = Hit(t, tri.primitive_id, i, false);
                        if any_hit {
                            return best;
                        }
                    }
                }
            } else {
                let left = node.first;
                let right = node.second_or_leaf;
                if left >= params.counts.x || right >= params.counts.x {
                    atomicOr(&diagnostics, BAD_INDEX);
                    return best;
                }
                let l = box_entry(nodes[left], ray, inverse, lower, best.t);
                let r = box_entry(nodes[right], ray, inverse, lower, best.t);
                if l != MISS_T && r != MISS_T {
                    if pending >= STACK_CAPACITY {
                        atomicOr(&diagnostics, STACK_OVERFLOW);
                        return best;
                    }
                    if l <= r {
                        stack[pending] = Pending(right, r);
                        index = left;
                        entry = l;
                    } else {
                        stack[pending] = Pending(left, l);
                        index = right;
                        entry = r;
                    }
                    pending += 1u;
                    continue;
                }
                if l != MISS_T || r != MISS_T {
                    index = select(right, left, l != MISS_T);
                    entry = select(r, l, l != MISS_T);
                    continue;
                }
            }
        }
        if pending == 0u {
            break;
        }
        pending -= 1u;
        let next = stack[pending];
        index = next.node;
        entry = next.entry;
    }
    return best;
}

fn geometric_normal(hit: Hit, point: vec3<f32>) -> vec3<f32> {
    if params.flags.y == 2u && hit.id == params.flags.x {
        return params.light_normal.xyz;
    }
    if hit.sphere {
        return (point - spheres[hit.slot].center) / spheres[hit.slot].radius;
    }
    return triangles[hit.slot].normal;
}

fn hit_material(hit: Hit) -> u32 {
    if params.flags.y == 2u && hit.id == params.flags.x {
        return params.counts.z - 1u;
    }
    if hit.sphere {
        return spheres[hit.slot].ids.y;
    }
    return triangles[hit.slot].material_id;
}
