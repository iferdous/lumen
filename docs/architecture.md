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
- `scene` holds materials, a stable primitive sequence, an optional sampled area emitter and a
  constant miss colour. Cornell is assembled from authored triangles in metres with an original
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

## Build and next boundaries

The project pins Rust 1.95.0 and locks its native dependencies in `Cargo.lock`. The CPU binary uses
Clap for CLI parsing, Image with PNG-only features, and Rayon for native-parallel rows. GPU and
windowing dependencies land with their respective features. Tracked files include the authored
fixture and benchmark summaries. Local toolchains, cargo cache, raw assets and renders can live on
SSK under the ignored directories in the checkout.

Stage 2 will compare its BVH results against the existing closest-hit and bounded occlusion
interfaces. Stage 3 will share the sampling, scene and camera conventions and define its packed
buffer ABI when the WGSL tracer is implemented.
