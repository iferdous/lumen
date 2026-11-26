# Stage 1 · Math and CPU path tracer

**Outcome.** A deterministic Cornell render with soft shadows, diffuse colour bleeding, and a path
trace you can debug on one pixel. It becomes the CPU reference for the GPU implementation. Allow 3–5
focused workdays. [Research and reading](docs/research.md#rendering-algorithms) ·
[Debugging guide](use-cases.md#cpu-renderer)

## Geometry, camera and scene

- Implement and unit-test `Vec3`, `Ray::at`, camera basis, ray–sphere, two-sided Möller–Trumbore
  ray–triangle intersection, and ray–AABB slabs. Use known numerical cases, inside or grazing hits,
  parallel axes, negative `t`, and near-degenerate triangles. Retain the geometric normal for
  sidedness and orient the shading normal against the incoming ray. Reject non-finite geometry and
  malformed camera configurations.
- Use right-handed Y-up, with the default camera on +Z looking toward −Z. Image origin is top-left,
  with samples jittered inside each pixel. Use vertical FOV and internal render aspect. Test the film
  centre with an unjittered continuous film coordinate, including at even resolutions. Use
  barycentrics `(1-u-v, u, v)` for `(v0, v1, v2)`. Specify an exclusive `t_min` and a
  caller-controlled closest-hit and visibility bound.
- Build an original Cornell-style room from five wall quads, two closed blocks and a downward-emitting
  quad slightly below the ceiling. This construction gives 36 triangles when each quad uses two
  triangles. Use inward-facing wall winding, a dark background, red left and green right walls, and
  neutral diffuse blocks. Store the camera, fixture dimensions, material values, emitter power and
  scale as versioned data.
- Add geometric normals, primitive ID and direct-only views. Map normals as `0.5 * (n + 1)` and show
  the geometric normal to diagnose winding. Include a way to trace a chosen pixel/sample and print its
  hit sequence, PDF, throughput and emitted or direct-light contribution.

## Integrator

1. Start single-threaded. At a diffuse hit, cosine-sample the hemisphere and multiply throughput by
   albedo because `f × cosθ / pdf` reduces to albedo for Lambertian sampling at that PDF. Use a delta
   ideal mirror with reflected direction and a documented reflectance. Use emissive geometry with
   explicit sidedness. Use the constant or procedural miss colour from the scene, black for Cornell.
   Keep a BSDF-only mode as a reference and diagnostic.
2. Add explicit area-light sampling (NEE) at each eligible diffuse hit. In the preview, choose one
   registered quad and sample uniformly across its area. If more quads are added, include
   light-selection probability in the PDF. Convert area density to solid-angle density using squared
   distance divided by the absolute emitter cosine. Check receiver cosine and emitter sidedness, then
   use a bounded visibility ray. For visible connections, add
   `throughput × BSDF × Le × receiver_cosine / pdf_solid_angle`. Exclude the light endpoint from the
   occlusion interval and offset the origin along the appropriate geometric-normal side.
3. In the NEE mode, count registered-emitter hits from camera rays and delta reflections. Omit the
   same direct-light contribution from BSDF continuation after diffuse hits when that emitter is
   covered by NEE. Continue to handle emission outside the sampled set and background misses under
   their own rules. This is the preview's simple partition of paths. A later glossy lobe would require
   revisiting that partition or adding multiple importance sampling.
   [PBRT simple path tracer](https://pbr-book.org/4ed/Light_Transport_I_Surface_Reflection/A_Simple_Path_Tracer)
4. Use an integer bounce cap defined as the number of allowed surface scattering events. Set the
   baseline to 3. A direct light connection from the visible diffuse surface uses one event. Allow
   arrivals at an emitter or the background after the final permitted scatter. Test a cap of 0
   (camera-visible emission and background), 1 (direct lighting), and 3 (indirect light). Keep the cap
   and transport policy in each render record.
5. Use f32 linear RGB for baseline parity and a fixed tuple of global seed, pixel ID and sample index.
   Choose an integer PRNG with specified wraparound and stream construction, document the exact
   algorithm and float conversion, and test repeatability across thread counts. Port those integer
   operations and test vectors in Stage 3. Accumulate before applying fixed exposure, Reinhard
   `c/(1+c)`, then the piecewise sRGB transfer once. Keep linear output available for analysis.
6. Add Rayon once the single-threaded render is correct. Parallelize independently by pixel or row and
   preserve per-pixel sample order. Support CLI flags for scene ID, width, height, spp, seed, bounce
   cap, threads, debug mode, and output format. Output PPM for inspection and PNG for sharing. Defer
   HDR file import and the Sponza full render.

## Acceptance and evidence

- Unit checks pass. A small seeded render is deterministic and finite. Verify light-off with a black
  background, an occluded versus visible emitter, and an ideal mirror that can see the emitter. At a
  tiny fixture, compare BSDF-only and NEE estimates over enough independent samples to check agreement
  within measured sampling error.
- Save a 400×300 draft and an 800×600, 100-spp Cornell still. Record floor regions near each coloured
  wall and a direct-only control. Compare the full-minus-direct linear region means. The indirect
  increment should favour red near the red wall and green near the green wall. Confirm on a higher-spp
  crop or independent seeds if it is close. Inspect for soft shadows and persistent pixel or edge
  artefacts.
- Measure single-thread and parallel release builds with identical seeds and settings. Record render
  time separately from encoding, and separately count primary, continuation and visibility rays if
  reporting throughput. Record which ray types the rate includes and whether counters were enabled in
  timed runs. See [planning targets](00-introduction.md#performance-targets).

See the [Stage 1 benchmark and acceptance evidence](README.md#stage-1-benchmark) for the
implemented fixture, local timings and checked floor regions.

Proceed to [Stage 2](03-stage-2-bvh.md) after the CPU correctness checks pass.
