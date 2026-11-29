# Lumen renderer and debugging guide

| Use this mode | When you need | First action |
|---|---|---|
| CPU still | A repeatable fixture, an individual ray trace, or a headless run | Render a small image with a fixed seed and log one pixel/sample |
| GPU offline | A high-sample hero image or a numerical quality reference | Reuse the saved camera and scene IDs, then export linear and display output |
| Native live | Find camera poses and measure motion at a fixed internal resolution | Save position, orientation and FOV. Enable the normals view to inspect geometry |
| Web demo | A link a visitor can open without installing tools | Check Cornell first, then verify the fallback with WebGPU disabled |
| Light playground | Show geometry, visibility and transport updating together | Drag the emitter and watch the near shadow shift, then pause to accumulate indirect light |
| Product lighting study | Choose where a matte object and its cast shadow read clearly in a still | Render both softbox positions at the same camera and compare the fixed patches. [Desktop dial study](docs/studio-lighting.md) |

## CPU renderer

Work through geometry, intersections, visibility, lighting and display in that order. Hold the
fixture, seed and pixel coordinates fixed while switching diagnostics. The
[CPU tracer stage](02-stage-1-math-and-cpu-path-tracer.md) defines the conventions.

### A dark room or missing colour bleeding

1. Confirm the film framing and geometry with primitive IDs and geometric normals. With
   `0.5 * (n + 1)` in linear values, the inward normal of the left wall is approximately
   `(1, .5, .5)`, the right wall `(0, .5, .5)`, and the floor `(.5, 1, .5)`. Display encoding changes
   the shown RGB numbers.
2. Pick a floor pixel. Calculate its plane intersection by hand and verify hit distance, triangle ID
   and front-face orientation. If the BVH is enabled, compare the same ray against brute force.
3. Test the emitter alone. Confirm that a point facing the light receives energy, that a blocker
   removes the direct term, and that the emitter normal faces the receiver. Inspect the visibility
   segment, receiver and emitter cosines and PDF when the direct view is too dark.
4. Compare a direct-only image with the three-scatter render in linear space. Use fixed floor regions
   away from occlusion edges. In the full render, the nearby red wall should strengthen the red
   channel relative to the direct-only control. The analogous green check applies near the other wall.
   High variance at low spp can hide both effects.
5. If linear radiance is plausible and the displayed image is wrong, test known RGB patches through
   the display path. Exposure and Reinhard operate on linear values. sRGB conversion happens exactly
   once, in the shader or at the target as configured.

### A black patch or a missing triangle

- Use IDs and normals to distinguish missed geometry from a surface that receives little light. Replay
  its ray against brute force and the BVH. On disagreement, check leaf ranges, child bounds, slab
  boundaries and pruning by the current closest hit.
- Inspect the determinant sign and winding if a triangle is missing from both. The default
  intersection is two-sided. Shading normal orientation and emitter sidedness are separate
  calculations.
- Log degenerate or non-finite faces during import and compare with the asset manifest. Shared-edge
  misses in Möller–Trumbore can be floating-point edge cases. Use a targeted reproduction to
  distinguish them from a packing, transform or AABB failure.

### Shadow acne or fireflies

- For persistent dark specks, test visibility-ray origin offset and endpoint. Too little offset can
  cause self-hits. Too much can detach the shadow or leak light across thin geometry. Check both the
  shadow and continuation rays at the scene's recorded scale.
  [PBRT rounding error](https://pbr-book.org/4ed/Shapes/Managing_Rounding_Error)
- For bright spikes, log the path PDF, throughput and emitter term. Compare several independent seeds
  and a higher-spp crop. Small PDFs, duplicated direct contributions and invalid normals can look like
  rare but legitimate paths. Explicit light sampling reduces variance for the preview emitter while
  preserving the specified estimator.
- If a display preview clamps highlights, keep the unclamped output for parity and the quality
  reference, and disclose any clamping in the published settings.

## GPU offline renderer

Use [Stage 3](04-stage-3-gpu-offline-renderer.md) for native GPU stills and the CPU/GPU parity
workflow. Start with the same camera, dimensions, scene, seed, sample indices and bounce cap. When CPU
and GPU disagree, compare sentinels, single-ray data and linear crops before comparing screenshots.
Check host/WGSL field offsets and stride if geometry looks scrambled. For a quality reference, follow
the [benchmark protocol](08-stage-7-benchmark-and-comparison.md#image-quality-protocol).

## Live viewer and browser

Use the [native viewer](05-stage-4-live-gpu-renderer.md) to find a hero angle and save the camera
parameters so the offline and web viewers can reproduce it. Record both the window or canvas size and
the internal pixels. Prove stable motion with a fixed path and frame intervals. An idle view shows how
the same state converges. If moving frames smear, check radiance revisions and whether the renderer
cleared both sum and count.

Start the [browser demo](README.md#run-the-webgpu-demo) from the built project subpath. The viewer
status distinguishes browser support, adapter and device creation, limits, pipeline, file loading
and device loss. Use Retry after a transport or device failure. The verification harness exercises
those paths while keeping the static still visible. [Web verification procedure](06-stage-5-web-demo.md#reproduce)

## Light playground

Start in the fixed Cornell playground view. Drag the light across the room and watch the occlusion
patch move. Release it and let the image settle. Compare two fixed light positions with the same
camera to show how much of the change comes from direct illumination and how much comes from diffuse
bounces. [Stage 6](07-stage-6-tiny-runtime-light-playground.md)
