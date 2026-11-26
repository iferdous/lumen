# Stage 7 · Benchmark and three.js comparison

**Outcome.** A reproducible set of measurements and matched views explains the frame-time and
image-quality trade-offs. Cornell is the required browser comparison. Allow 3–5 focused workdays. Keep
[native live measurements](05-stage-4-live-gpu-renderer.md) visible as a distinct workload.

## Run matrix

| Workload | Configuration | What it establishes |
|---|---|---|
| Cornell browser | Lumen WebGPU and a pinned three.js WebGL configuration | Browser frame intervals and image error for the same authored scene and camera |
| Sponza native | Lumen Metal, full McGuire variant | Renderer scaling and the fixed-resolution motion target |
| Sponza browser, optional | Lumen and three.js with the same prepared variant on the same browser | Browser comparison for the named variant |
| Optional baseline | three.js WebGPU with documented effects and confirmed backend | Cost and quality of a second configuration |

Cornell and Sponza use versioned scene manifests and camera paths. Both browser renderers consume the
same source geometry, transforms, frame dimensions, vertical FOV and timestamps or pose list. Match
output framing, exposure and colour transform, and record differences in material, light and occlusion
models. The floor and wall crops should use the same pixels. Freeze settings before reported runs.

Use a tuned three.js configuration with documented shadow settings and antialiasing. For Cornell,
describe how the ceiling emitter's visible mesh, direct illumination and shadows are represented. The
three.js `RectAreaLight` documentation lists shadow casting as unsupported. A documented grid of
shadow-casting lights is one plausible approximation. Pick and calibrate it on a fixed view or neutral
region, record the settings, then hold exposure and all settings fixed across measured poses. If
three.js WebGPU is added, log its real backend and list exactly which post-processing effects are
active. [three.js RectAreaLight](https://threejs.org/docs/pages/RectAreaLight.html) ·
[three.js WebGPURenderer](https://threejs.org/docs/pages/WebGPURenderer.html)

## Throughput protocol

1. Store one timed 60-second path per workload, and a separate ordered frame list for image captures.
   Use release builds and identical 800×600 internal and output pixel extents for the baseline where
   practical. Record canvas pixels and DPR, and check that hidden browser scaling does not change the
   workload. Disable adaptive resolution.
2. Use a visible focused browser tab, the same browser build and device, and comparable power and
   thermal conditions. Warm up per renderer for at least 10 seconds and complete scene upload, shader
   compilation and pipeline creation before the timed interval. Run each configuration three times,
   alternating the order when comparing two renderers. Retain per-run statistics and raw timestamps.
   Report the median of the three run medians, the run-to-run range, and p95 per run. Document
   interruptions and include the reason for any rerun.
3. Time intervals between render-loop frames that submit new work. Record median and p95 in
   milliseconds, `1000 / median_ms` as median-derived FPS, frame count and timing source. Label
   browser results display-paced when appropriate, including display refresh. Record native present
   mode and pacing. When available, add separately labelled GPU execution timestamps for the relevant
   passes. Browser frame intervals and GPU execution time answer different questions.
4. Keep setup, payload and shader compile costs separate. Use the Stage 2 ray corpus for CPU
   throughput and the Stage 3 dispatch/readback boundary for offline timings. Capture raw timings and
   settings to JSON or CSV, with code commit, run ID, command, fixture and path hashes, OS, adapter,
   backend, viewport, internal resolution, sampling policy, seed, bounce cap, render options, and
   timestamp.

## Image quality protocol

1. Choose representative poses and crop coordinates before measurement. Capture aligned images at the
   same exact poses. For interactive quality, replay a fixed pose sequence and capture the same frame
   indices. Record Lumen’s 1 spp and the exact history state of each renderer. Use an additional
   labelled stationary comparison if showing accumulated quality. Capture these frames outside the
   throughput run.
2. Generate a high-sample reference per pose with the validated offline tracer and the same scene and
   transport policy. Aim for 4,096 spp, with independent streams or checkpointed batches to estimate
   remaining reference noise. Record the spp, seed, depth, lighting, exposure, wall time and any
   clamping. Use separate seeds from the views being scored. Check that independent high-sample
   estimates agree closely enough to resolve reported differences. When reference uncertainty is
   comparable to a claimed gap, record the gap as inconclusive. A finite-depth, same-integrator
   reference measures agreement with Lumen's stated model.
3. Produce aligned display-referred sRGB exports through the agreed transform. Decode the exports to
   bounded linear sRGB before computing RGB PSNR with peak 1. For mean ΔE00, transform the same
   exports to CIELAB with an explicitly documented white point and adaptation, and validate the
   implementation against the authors' samples. Document pixel masks, crops and whether there was any
   quantization. Keep per-pose values and label any aggregate.
   [CIEDE2000 validation data](https://hajim.rochester.edu/ece/sites/gsharma/ciede2000/) ·
   [W3C colour conversion](https://www.w3.org/TR/css-color-4/#color-conversion-code)

## Acceptance and publication

Run a small harness smoke test, check stable scene/camera/framing settings, and confirm that skipped
rows carry reasons. Review capture alignment and references before generating the README and
comparison page from the same recorded runs. Publish side-by-side captures, raw run links, timing
distributions and plain-language findings including where each configuration leads, where results tie
and which differences are inconclusive. Use the
[release checklist](09-stage-8-hardening-and-release.md) next.
