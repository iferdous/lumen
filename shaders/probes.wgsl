// Test entry point appended to the production shader. Keep integer bits intact
// across readback so IDs and the PCG stream can be compared exactly.
struct Probe {
    a: vec4<f32>,
    b: vec4<f32>,
    tags: vec4<u32>,
}
@group(1) @binding(0) var<storage, read> probes: array<Probe>;
@group(1) @binding(1) var<storage, read_write> answers: array<vec4<u32>>;

fn float_words(value: vec3<f32>, last: u32) -> vec4<u32> {
    return vec4<u32>(bitcast<vec3<u32>>(value), last);
}

@compute @workgroup_size(8, 1)
fn probe_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= arrayLength(&probes) {
        return;
    }
    let p = probes[id.x];
    let slot = p.tags.y;
    let field = p.tags.z;
    var result = vec4<u32>(0u);
    switch p.tags.x {
        case 0u: {
            var seed = sample_seed(slot, field, p.tags.w);
            for (var i = 0u; i < 4u; i++) {
                result[i] = next_u32(&seed);
            }
        }
        case 1u: {
            let ray = Ray(p.a.xyz, p.b.xyz);
            let hit = trace_bvh(ray, p.a.w, p.b.w, false);
            if hit.id == MISS_ID {
                result = vec4<u32>(MISS_ID, 0u, MISS_ID, 0u);
            } else {
                let blocker = trace_bvh(ray, p.a.w, p.b.w, true);
                result = vec4<u32>(hit.id, bitcast<u32>(hit.t), hit_material(hit), u32(blocker.id != MISS_ID));
            }
        }
        case 2u: {
            let ray = camera_ray(p.a.x, p.a.y);
            result = float_words(ray.direction, bitcast<u32>(ray.origin.z));
        }
        case 3u: {
            let direct = direct_sample(p.a.xyz, p.b.xyz, vec3<f32>(1.0), p.a.w, p.b.w);
            result = float_words(direct.rgb, u32(direct.visible));
        }
        case 4u: {
            let node = nodes[slot];
            result = select(float_words(node.lo, node.first), float_words(node.hi, node.second_or_leaf), field != 0u);
        }
        case 5u: {
            let tri = triangles[slot];
            switch field {
                case 0u: { result = float_words(tri.origin, tri.primitive_id); }
                case 1u: { result = float_words(tri.edge_u, tri.material_id); }
                case 2u: { result = float_words(tri.edge_v, bitcast<u32>(tri.parallel_epsilon)); }
                case 3u: { result = float_words(tri.area_normal, tri.reserved0); }
                default: { result = float_words(tri.normal, tri.reserved1); }
            }
        }
        case 6u: {
            let material = materials[slot];
            result = float_words(material.value, material.kind);
        }
        case 7u: {
            let sphere = spheres[slot];
            result = select(float_words(sphere.center, bitcast<u32>(sphere.radius)), sphere.ids, field != 0u);
        }
        case 8u: {
            switch field {
                case 0u: { result = bitcast<vec4<u32>>(params.light_origin_area); }
                case 1u: { result = bitcast<vec4<u32>>(params.light_u); }
                case 2u: { result = bitcast<vec4<u32>>(params.light_v); }
                case 3u: { result = bitcast<vec4<u32>>(params.light_normal); }
                default: { result = bitcast<vec4<u32>>(params.light_value); }
            }
        }
        default: {}
    }
    answers[id.x] = result;
}
