# Lumen project direction

Lumen is a software-BVH path tracer in Rust and WGSL, with a CPU reference, a GPU still renderer, and
a shared native/browser GPU viewer. Its signature demo is an interactive Cornell Box. Move the ceiling
emitter and watch shadows shift, then stop and watch the indirect lighting converge. Use full McGuire
Crytek Sponza to measure how the native renderer handles a substantial scene.

The project is a graphics, applied mathematics, and GPU systems portfolio piece for Summer 2027
internships. The strongest evidence is an implementation Ismam can explain, a demo someone can open,
and a benchmark another developer can reproduce. **Lumen** is the working name. Its place alongside
the other portfolio projects is a separate decision.

## Preview scope

| Deliverable | Preview requirement |
|---|---|
| CPU still renderer | Original Cornell-style scene, hand-written ray math, diffuse reflection, emissive geometry, deterministic renders and debug views |
| BVH | Median builder, flattened traversal, brute-force agreement and measured throughput. Try binned SAH once median is stable |
| GPU renderer | Shared WGSL integrator for offline and progressive live rendering, validated on Metal first and reused on WebGPU |
| Public demo | Interactive Cornell Box on desktop Chromium, a draggable light in a controlled variant, and a static fallback when GPU startup fails |
| Scale workload | Native full McGuire Crytek Sponza with imported triangles, flat material colours and a documented lighting rig |
| Comparison | Cornell Box in the same browser for Lumen and three.js. Add Sponza if both renderers can load the same prepared scene under the same conditions |
| Release evidence | Reviewed code and shaders, reproducible commands, asset provenance, raw measurements, and scoped résumé claims |

Stretch work includes reduced Sponza for public browsers, a Sponza walkthrough, more lights, HDR file
loading, rough/specular materials beyond an ideal mirror, and Bistro. Cut stretch work before
compromising the Cornell demo or validation. Scope excludes hardware ray queries, full PBR, temporal
reprojection or denoising, engine tooling, networking, mobile-native clients, and paid services. The
source handoff records a preference for standard graphics scenes over a RoboCup field.

## Design decisions for this revision

These are planning defaults. Record changes and their effects in the implementation repo when they
occur.

| Decision | Default and trade-off |
|---|---|
| Public scene and performance scene | Cornell is the fast-loading public demo. Full Sponza is the native stress workload. A simplified browser Sponza would have its own asset ID and results |
| Lighting | Begin with a small BSDF-only CPU estimator to learn and diagnose. Add explicit sampling of one emissive quad at diffuse hits before the GPU port. Small emitters otherwise yield many dark one-sample frames |
| Materials | Lambertian, emissive and ideal mirror. Ideal mirror provides a deterministic specular case. Rough metal, glass and texture-driven PBR can wait |
| Runtime | One draggable emissive quad in a Cornell variant. Keep static geometry and the BVH resident while updating the small emitter record |
| Colour | Linear RGB radiance, fixed Reinhard tone mapping and one sRGB encoding step. Debug and parity checks use linear values before display transforms |
| Comparison | Start with a pinned, tuned three.js WebGL baseline against Lumen WebGPU in the same Chromium browser. Add a separately labelled three.js WebGPU row if configured and validated |
| Completion | Correctness gates and feature acceptance determine whether dependent work can proceed. Performance targets guide profiling and constrain public claims |
| Timing | About 21–36 focused workdays across Stages 0–8, with an optional separate one-day spike. At three focused days per week, that is roughly 7–12 weeks. Re-estimate after CPU correctness and the first native GPU run |

Write original Rust and WGSL around the project’s own scene conventions. At each milestone, keep one
design note and one test case you can explain from the observed result. The first milestone is a
reproducible CPU Cornell image. The second is native GPU parity and a measured Sponza run. The third
is a hosted Cornell playground and the comparison. Review the evidence at each milestone. The owner
chooses the repository location and visibility, optional features that change scope, and when to
publish.

## Architecture

```text
Scene description and camera
        |
        +--> CPU tracer --> linear image --> display transform --> PNG/PPM
        |
        +--> flat BVH + triangles + materials + emitters
                  |
                  +--> shared WGSL tracer --> linear accumulation
                            |                      |
                     offline readback       display pass --> native/browser surface

Viewer and playground update the camera and emitter parameters.
They invalidate accumulation when those inputs change.
```

Share scene definitions, camera conventions, host packing, and GPU pipelines. Keep windowing, asset
I/O, and input in the platform layer. Use Rust, wgpu/WGSL, winit for the native window, and Trunk for
the WASM build. Select compatible versions in Stage 0 and pin the resolved set. Run CPU tests in
GitHub Actions across macOS, Linux, and Windows. Record which real adapters and browsers ran the GPU
checks.

Use right-handed, Y-up world coordinates and a camera looking down −Z in the default Cornell view.
Scene units are metres after an explicit import transform. RGB scene parameters are linear, with
source sRGB colours decoded on input if applicable. Document pixel origin, film framing, triangle
winding, emitter sidedness, the ray interval, and the counting rules for samples and bounces.
[Stage 1](02-stage-1-math-and-cpu-path-tracer.md) defines the conventions that the GPU port must
preserve.

## Performance targets

The rows below are **planning targets**. See the [Stage 1 CPU benchmark](README.md#stage-1-benchmark),
the [Stage 2 BVH benchmark](README.md#stage-2-bvh-and-sponza), the
[Stage 3 Metal benchmark](README.md#stage-3-metal-benchmark), the
[Stage 4 native motion benchmark](README.md#stage-4-native-motion-benchmark), and the
[Stage 5 browser benchmark](README.md#stage-5-browser-benchmark) for measured results. Record the exact
M3 variant, OS, adapter, build, resolution, spp, bounce cap, sampling strategy, and timing method.
Use the actual loaded triangle count and asset ID.

| Workload | Target | Measurement |
|---|---:|---|
| CPU Cornell, 800×600, 100 spp | <60 s single-thread, <15 s parallel | Render wall time, matched seed and settings |
| CPU Sponza BVH | ≥10× throughput vs brute force | Same fixed ray corpus, timed traversal with construction excluded |
| GPU offline Sponza, 1920×1080, 100 spp | <10 s | Dispatch through completed readback, with setup and encode reported separately |
| Native live Cornell, 800×600 | 60 FPS | Fixed internal resolution, 1 spp per moving frame, 60-second path |
| Native live Sponza, 800×600 / 1280×720 | ≥30 FPS / 30 FPS stretch | Fixed internal resolution, 1 spp per moving frame, 60-second path |
| Browser Cornell, 800×600 | 30 FPS | Chromium on the M3, same fixed internal resolution and 60-second path |
| Public Cornell playground, 800×600 | 30 FPS while dragging | Scripted 60-second drag plus manual input checks on native and web |

Report median and p95 frame intervals in milliseconds. If 30 FPS is reached on Sponza, say where, at
what internal resolution, and with which settings. If it is missed, report the actual result and use
the Cornell demo as the interactive example. The
[benchmark protocol](08-stage-7-benchmark-and-comparison.md) specifies warm-up, repetition and
capture.

## Scene policy

- **Cornell fixture.** Build an original scene in code, inspired by Cornell’s diffuse interreflection
  experiment. Use a fixed camera and lighting rig for validation. Use a separate fixture ID for the
  movable-emitter variant. [Cornell Box background](https://bowers.cornell.edu/cornell-box)
- **Crytek Sponza.** Use the McGuire OBJ as the primary source. The archive lists 262,267 source
  triangles and CC BY 3.0. Record the exact archive, selected files, preprocessing and loaded count.
  [McGuire asset metadata](https://casual-effects.com/g3d/data10/common/model/crytek_sponza/info.js)
- **Optional assets.** Use a generated dense mesh for repo and CI tests. Bistro and Stanford scans are
  optional research workloads and have separate terms and import costs.
  [Asset details and sources](docs/research.md#scenes)

## Terms used in the plan

| Term | Meaning |
|---|---|
| Primary ray | The ray launched through the camera sample. Its path may spawn continuation and visibility rays |
| Bounce | A surface scattering event on a camera-to-light path. A cap limits which paths the estimator can represent |
| Samples per pixel (spp) | Number of camera paths averaged per pixel. One sample can involve several ray queries |
| BVH and AABB | A bounding volume hierarchy groups primitives in axis-aligned bounding boxes so a missed box can skip a subtree |
| Next-event estimation (NEE) | Sample a light at a surface and test the connecting segment for occlusion |
| Accumulation | Average independent samples from the same render state. Reset the sum and count when those samples cease to describe the current view |
| High-sample reference | A converged numerical estimate for a specified scene and estimator. Finite depth, missing transport effects and scene approximations limit what it can establish |
| BSDF and PDF | A BSDF describes how a surface redirects light. A PDF describes how likely a sampled direction or surface point is, under its stated measure |
| SAH | Surface area heuristic, a cost estimate used to choose BVH splits |
| Compute shader | GPU program dispatched over workgroups. Lumen uses it to trace a camera sample for each pixel and uses a separate pass to present the colour |
| Tone mapping and sRGB | Tone mapping compresses scene radiance. The sRGB transfer encodes the resulting values for display or export |
| Frame interval | Elapsed time between render-loop frames that submit work. A GPU timestamp measures work on the GPU timeline |
