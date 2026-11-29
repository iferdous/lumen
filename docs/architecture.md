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
material IDs, and stack depth. GPU upload checks each packed array against the smaller of
the enabled storage-binding and buffer limits.

## Sponza preparation

The [asset manifest](../assets/crytek-sponza.json) pins the archive, OBJ and MTL by SHA-256.
The renderer keeps source winding, uses fan splits for quads, and multiplies XYZ by 0.01 to
work in metres. All 25 authored diffuse coefficients are white. The still uses those coefficients,
a procedural sky that interpolates from `(0.18, 0.21, 0.25)` to `(0.48, 0.59, 0.78)`,
and a downward 28×11 m area emitter at y=16 m with radiance `(6.0, 5.7, 5.4)`. The camera
is at `(-10.0, 2.2, -0.35)` and looks at `(9.0, 4.5, 0.4)` with a 50° vertical FOV.
The importer uses flat diffuse shading with geometric normals.

## Stage 3 GPU renderer

```text
Rust scene and settings -> validated flat BVH and tracing bindings
                                  |
     scene.wgsl + trace.wgsl + accumulate.wgsl
                                  |
                     linear RGB sums + counts
                          /                  \
     mapped offline staging buffer          fullscreen display.wgsl
                  |                          offscreen attachment
     Frame -> linear PFM / encoded PNG or PPM
```

`GpuContext` requests a headless wgpu device asynchronously. Lumen enables core WebGPU limits,
checks the required bindings and dispatch geometry, and logs the enabled device limits alongside
hardware maxima. `GpuTracer` reuses the CPU camera, scene and flat BVH. CPU-only builds keep wgpu
optional. `scene.wgsl` implements near-first BVH traversal and direct sphere tests. The traversal
stack uses a power of two at least as large as the validated tree bound, with a hard ceiling of 64.
The full Sponza SAH tree gets 32 slots from its 26-entry bound. A storage diagnostic word reports
invalid indices, stack overflow and non-finite output.

The tracing group binds one uniform and six storage buffers. All offsets are in bytes.

| Binding | Record and size | Byte offsets |
|---:|---|---|
| 0 | Tracing uniform, 240 | 0, 16, 32, 48 camera vectors. 64 extent, 72 target spp, 76 batch spp. 80 seed, 84 cap, 88 technique, 92 view. 96 buffer counts, 112 scene flags. 128 horizon, 144 zenith. 160 emitter origin and area, 176 and 192 edges, 208 normal, 224 radiance |
| 1–2 | BVH node, 32 and triangle, 80 | See the [packed storage contract](#packed-storage-contract) |
| 3 | Material, 16 | 0 RGB, 12 material kind |
| 4 | Direct sphere, 32 | 0 center, 12 radius, 16 primitive ID, 20 material ID, 24 and 28 reserved |
| 5 | Pixel accumulation, 16 | 0 RGB sum, 12 sample count as an exactly representable f32 |
| 6 | Diagnostics, 4 | 0 atomic bitmask |

The uniform, material and sphere records have 16-byte alignment. An empty scene array uses a
zero-filled fallback record to keep its binding valid, and the uniform retains the logical count
of zero. Rust offset tests and GPU probes check both layout and array stride.

Each invocation owns a single pixel. It uses the stored count as the next sample index,
preserving the sequence across dispatches. The default is 8×8 invocations, four samples per
dispatch and up to four passes in each offline submission. The final dispatch clamps its batch at
the target spp. After readback, Rust verifies each count and checks the diagnostic word and finite
values before encoding. The optional GPU time spans the start of the first compute pass through the
end of the last. CPU wall time starts before first-batch encoding and includes the copy and
completed staging readback. The CLI times import, setup, decode and encoding separately.

The display shader reads the same linear storage and applies the CPU display curve. The native
viewer uses the shared sample and display passes.

## Stage 4 native viewer

```text
winit input and window events
      |                     |
 camera + render state    physical surface extent
      |                     |
 radiance invalidation     surface configuration
      |                     |
 shared trace + count  ->  fit and display  ->  queue present
```

`gpu-live` owns the winit event loop and calls `LiveRenderer` with a surface-compatible
`GpuContext`. The renderer owns the camera, tracing parameters, fixed film extent and progressive
history. The command sequence is uniform update, optional clear, one sample dispatch, display and
presentation. Regular drawing stays on the device. The window title shows the scene, current film
pixels, sample count, recent frame interval and view.

- A radiance change invalidates the history. Camera and renderer parameter updates keep the
  BVH, triangle and material uploads resident. Internal resize creates a new film buffer and
  updates projection using its aspect. Replacing a scene uploads its resources and uses the same
  invalidation. The Stage 6 emitter update stages its origin in the tracing uniform and keeps the
  uploaded scene resident.
- A submission after invalidation starts with count 1. Further frames at a stationary view reach
  the 256-spp default cap. Primary diagnostic views require one sample. The host advances the
  generation once per reset and keeps the same seed within a generation. The WGSL count still
  chooses the per-pixel sample index. Exposure and surface-only resize reuse the linear film.
- Window events own the physical surface extent. A centered viewport preserves the film aspect
  while allowing scaling. A lost native surface gets recreated and reconfigured with capabilities
  from the existing adapter. Renderer history persists across successful surface-only recovery.
- At most two submitted frames can await GPU completion. The event loop polls with short waits
  when both slots are occupied. At benchmark end and close it keeps processing events while the
  outstanding submissions finish.
- Benchmarks replay a versioned path with a locked film and surface configuration. Timing readbacks
  carry two 64-bit timestamps per measured compute pass. Capture mode separately copies rendered
  surface textures for motion and convergence inspection. Blocking map and PNG work stay in that
  evidence mode and the Stage 3 offline path.

## Stage 5 web viewer

`lumen-web` compiles `LiveRenderer`, render settings, camera control and the procedural
Cornell fixture to WebAssembly. It reuses the WGSL accumulation and display passes, the
same packed geometry contract, and the versioned native Cornell benchmark path. Native OBJ
file I/O, rayon scheduling, PNG encoding and blocking staging readback remain native-target code.

The static page loads first. Its start action imports the generated browser module and
creates a WebGPU device for the canvas. Browser pipeline creation is covered by asynchronous
validation, internal error and allocation scopes. The backend checks for device loss
throughout use. The page keeps the still visible until a GPU submission has completed,
then switches to the canvas. A failed session restores the still, and Retry creates a new
canvas and GPU device.

Browser layout size and device pixel ratio determine the output canvas, with the film capped
at 800×600 before applying the 50%, 75% or 100% preset. Changing the internal film updates
projection and invalidates history. Output resize can preserve it. The browser host uses
`requestAnimationFrame` and at most two outstanding submissions. Movement submits one
sample per frame and shares the Stage 4 history rules. Stationary beauty caps at 128 spp.
The browser benchmark fixes the film and canvas at 800×600 and records host submission intervals.

## Stage 6 light playground

`cornell-playground` selects the same authored room and reference camera as `cornell`. The
GPU BVH in the playground contains the room's 34 static triangles. The tracer intersects
the registered ceiling quad analytically before traversing the BVH and keeps the nearest
surface. Shadow rays use the same intersection routine and a bounded segment. Light sampling
uses the same origin, edges, normal and area in the tracing uniform.

`LightControl` lives in each viewer and maps captured pointer positions through the fitted
film to camera rays. It compares the quad hit with the static surfaces to reject an occluded
pick, projects onto the emitter's horizontal plane, and keeps the initial grab offset. The
full light footprint stays inside the room with 0.09 m of wall clearance. The fixed plane is
2.78 m above the floor, above both blocks. Invalid rays retain the last valid position.

When the origin changes, `LiveRenderer::set_light_position` stages the new XYZ in the existing
16-byte origin-and-area lane and invalidates the same history as camera movement. The frame
uploads the 240-byte tracing uniform, clears old accumulation and dispatches its first sample
in queue order. Repeated input before the next submission coalesces to the latest origin.
The [Stage 6 measurements](../07-stage-6-tiny-runtime-light-playground.md#measurement)
exercise this path at a fixed camera and one sample per frame in both timing conditions.

## Build and next boundaries

The project pins Rust 1.95.0 and locks dependencies in `Cargo.lock`. Native tools use
Clap, Image with PNG-only features, Rayon, tobj and serde_json. Packed storage uses bytemuck.
The optional GPU build pins wgpu 30.0.2 and uses pollster for the native CLI entry point.
The `live` feature adds winit 0.30.13. The `web` feature uses wgpu's browser backend,
wasm-bindgen 0.2.130 and Trunk 0.22.2. A native Windows or Linux check builds the desktop
viewer, and the separate web job checks the WebAssembly target and packages the web bundle.
The Rust toolchain, cargo cache, raw assets, packed arrays and full render evidence are stored
locally on SSK in ignored directories.
