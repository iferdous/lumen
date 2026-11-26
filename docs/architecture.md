# Lumen architecture

## Stage 1 implementation

```text
cpu CLI -> scene + camera + render settings
                       |
           CpuRenderer (rows on 1 or N threads)
                       |
     one integer RNG stream per (seed, pixel, sample)
                       |
           integrator -> closest-hit / visibility
                       |
        f32 linear RGB -> PNG, PPM or linear PFM
```

- `math`, `camera` and `geometry` contain the renderer's vector and intersection math. Camera
  rays use a right-handed, Y-up world and top-left film coordinates. The vertical FOV is applied at
  the requested render aspect. Geometry reports a winding normal, and the integrator derives the
  face-forward normal separately.
- `scene` holds materials, a stable primitive sequence, an optional sampled area emitter and an
  environment. Cornell is assembled from authored triangles in metres with an original
  lighting rig and a black background. The fixture was inspired by the diffuse interreflection
  experiments described by [Cornell University](https://bowers.cornell.edu/cornell-box).
- `integrator` traces primary and continuation rays, plus bounded visibility rays in NEE mode.
  Geometric hits use `t_min < t <= t_max`. Closest-hit retains the lower primitive ID on exactly
  equal distances. AABB slab intervals are closed for conservative culling. A 0.1 mm geometric
  normal offset on Cornell separates secondary rays from their source surface. The visibility
  segment ends the same distance before the sampled emitter. Triangle tests reuse the edge cross product for the
  determinant and the distance numerator. This permits an early range rejection before computing
  barycentrics while preserving the final interval test. CPU dot products use explicit fused
  operations, which Stage 3 can account for in floating-point parity.
- `render` owns CPU work scheduling, diagnostics and image output. A single-thread run invokes the
  row loop directly. Parallel rendering uses an explicit Rayon pool and keeps each pixel's sample
  additions in the same order. It can instrument ray events in a separate run. PNG/PPM use exposure 1,
  per-channel Reinhard and one piecewise sRGB transfer. PFM stores untransformed linear f32 RGB.

## Transport conventions

One bounce is one scattering event. At cap 0, only camera-visible emission and the background
contribute. A diffuse-to-light connection consumes one event, so cap 1 shows direct lighting in
Cornell. The estimator accepts emission and background arrivals after the final allowed scatter.
A cap of 3 is the Stage 1 comparison baseline.

For Lambertian scattering, cosine sampling cancels the cosine and PDF terms, leaving the surface
albedo in the continuation throughput. The one registered quad is sampled uniformly over its area
at each eligible diffuse hit. Its directional PDF is `distance² / (area × emitter cosine)`. The
geometric normal determines which side emits. To avoid duplication, the NEE mode skips emission
from registered-light hits reached directly after a diffuse scatter. Camera hits, ideal mirror
connections, unregistered emitters and background arrivals retain their usual contributions.
If the last diffuse hit has already sampled the sole emitter and the scene has a black background,
the remaining BSDF segment cannot contribute. The tracer skips it. The BSDF-only mode checks the
same transport without explicit light samples.
[PBRT, A Simple Path Tracer](https://pbr-book.org/4ed/Light_Transport_I_Surface_Reflection/A_Simple_Path_Tracer)

## Reproducible sample streams

`sampling` uses the 32-bit PCG RXS-M-XS permutation. All integer multiplication and addition wrap
modulo 2³². The advance step is `state × 747796405 + 2891336453`. Permutation uses
`word = ((state >> ((state >> 28) + 4)) ^ state) × 277803737` and returns `(word >> 22) ^ word`.
Define `hash(x)` as permutation after one advance. Seed a path with
`hash(hash(hash(seed) ^ pixel_id) ^ sample_index)` and advance before drawing. Use its high 24 bits
times exactly 2⁻²⁴ for `[0, 1)` floats. The pixel ID is `x + y × width`. A golden sequence in
`src/sampling.rs` establishes integer parity for the future WGSL port.
[Jarzynski and Olano, Hash Functions for GPU Rendering](https://jcgt.org/published/0009/03/02/)

## Stage 2 traversal

`Bvh::build` groups triangle bounds into a binary hierarchy. The median builder splits the
longest centroid extent at the median, with ties ordered by original primitive ID and a target
of four triangles per leaf. The surface area heuristic (SAH) evaluates 16 bins along each usable
axis. Its cost is one unit for the branch plus each child's primitive count weighted by relative
surface area. SAH can retain a leaf of up to 16 triangles when a split costs at least as much as
the leaf. Missing or highly skewed splits fall back to the median when a split is needed.

Triangle bounds expand by at least 10 μm, or eight f32 epsilons times the largest absolute
coordinate per axis. Traversal visits the smaller slab entry first and prunes against the
current closest hit. The upper distance bound includes equality, so exact ties use the lowest
original primitive ID regardless of visit order. Visibility uses an early exit within the caller's
bounded segment. Spheres use direct intersection and merge into the same query. Flat and builder
layouts share the iterative traversal and triangle-intersection kernel.

The root has depth one. Pushing the far child and then the near child can leave at most one
pending sibling per ancestor. That makes maximum tree depth a conservative bound on simultaneous
stack entries, including the root. Construction caps depth at 64 and traversal raises a
diagnostic if this invariant is violated.
[PBRT bounding volume hierarchies](https://pbr-book.org/4ed/Primitives_and_Intersection_Acceleration/Bounding_Volume_Hierarchies)

## Packed storage contract

Both Rust records are `repr(C, align(16))` and implement `Pod`. Unit tests check every offset,
size and alignment against the WGSL storage-buffer layout. File exports on little-endian hosts
are byte copies of the same arrays. [WGSL alignment and size](https://www.w3.org/TR/WGSL/#alignment-and-size)

| Record | Size and stride | Byte offsets and fields |
|---|---:|---|
| `PackedNode` | 32 bytes | 0 min xyz, 12 first, 16 max xyz, 28 second or leaf |
| `PackedTriangle` | 80 bytes | 0 origin xyz, 12 primitive ID, 16 edge U xyz, 28 material ID, 32 edge V xyz, 44 parallel epsilon, 48 area normal xyz, 60 reserved, 64 unit normal xyz, 76 reserved |

For branches, `first` and `second_or_leaf` are child node indices. For leaves, bit 31 of
`second_or_leaf` is set, the low 31 bits store the count, and `first` is the starting slot in
the contiguous triangle array. Triangle slots can move during building. Primitive IDs keep their
original scene order, including gaps for directly tested spheres. Packed triangle records contain
the original CPU intersection coefficients, which avoids differences from reconstructing rounded
vertex positions.

Flattening validates root and child indices, leaf coverage, bounds containment, primitive and
material IDs, and stack depth. The byte-limit helper checks each buffer against the smaller of
the requested storage-binding and buffer limits. Stage 3 can pass the chosen adapter's actual
limits and use the records for its WGSL readback checks.

## Sponza preparation

The [asset manifest](../assets/crytek-sponza.json) pins the archive, OBJ and MTL by SHA-256.
The renderer keeps source winding, uses fan splits for quads, and multiplies XYZ by 0.01 to
work in metres. All 25 authored diffuse coefficients are white. The still uses those coefficients,
a procedural sky that interpolates from `(0.18, 0.21, 0.25)` to `(0.48, 0.59, 0.78)`,
and a downward 28×11 m area emitter at y=16 m with radiance `(6.0, 5.7, 5.4)`. The camera
is at `(-10.0, 2.2, -0.35)` and looks at `(9.0, 4.5, 0.4)` with a 50° vertical FOV.
The importer uses flat diffuse shading with geometric normals.

## Build and next boundaries

The project pins Rust 1.95.0 and locks dependencies in `Cargo.lock`. Native tools use
Clap, Image with PNG-only features, Rayon, tobj and serde_json. Packed storage uses bytemuck.
The Rust toolchain, cargo cache, raw assets, packed arrays and full render evidence are stored
locally on SSK in ignored directories. Stage 3 will port the validated scene and traversal
conventions to WGSL, beginning with the two packed storage records.
