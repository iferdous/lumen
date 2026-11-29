# Stage 7 · Benchmark and three.js comparison

**Outcome.** A reproducible set of measurements and matched views explains the frame-time and
image-quality trade-offs. Cornell is the required browser comparison. Allow 3–5 focused workdays. Keep
[native live measurements](05-stage-4-live-gpu-renderer.md) visible as a distinct workload.

## Run matrix

| Workload | Configuration | What it establishes |
|---|---|---|
| Cornell browser | Lumen WebGPU and a pinned three.js WebGL configuration | Browser frame intervals and image error for the same authored scene and camera |
| Sponza native | Lumen Metal, full McGuire variant, offscreen texture | Renderer scaling and tracing-pass headroom on the fixed-resolution motion path |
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
   workload. Disable adaptive resolution. Native background runs lock the GPU texture and
   film extents to the same size.
2. Use a visible focused browser tab, the same browser build and device, and comparable power and
   thermal conditions. Warm up per renderer for at least 10 seconds and complete scene upload, shader
   compilation and pipeline creation before the timed interval. Run each configuration three times,
   alternating the order when comparing two renderers. Retain per-run statistics and raw timestamps.
   Report the median of the three run medians, the run-to-run range, and p95 per run. Document
   interruptions and include the reason for any rerun.
3. Time intervals between render-loop frames that submit new work. Record median and p95 in
   milliseconds, `1000 / median_ms` as median-derived FPS, frame count and timing source. Label
   browser results display-paced when appropriate, including display refresh. Record native present
   mode for the window cohort and queue submission returns for the native offscreen cohort. When
   available, add separately labelled GPU execution timestamps for the relevant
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

## Implementation and verification

The [Stage 7 comparison page](benchmarks/results/stage-7/comparison.md) contains matched stills,
per-pose and per-patch scores, timing distributions and scoped findings. The
[verified manifest](benchmarks/results/stage-7/manifest.json) records exact inputs,
configuration, reference-stream disagreement and the executable source commit. The
[raw timing archive](benchmarks/results/stage-7/raw-timings.zip) contains the accepted traces and
window-visibility notes. The complete working set, including all six scene-linear references,
is stored on SSK under `out/stage-7/`.

The completed native series uses `gpu-live --offscreen` on the full Sponza fixture. It runs the
same native tracing and display passes into an sRGB GPU texture, bypassing the window event
loop, with up to two submissions in flight. Each camera pose restarts accumulation at one
sample per pixel. The report retains the earlier valid window results as separate observations
and archives the interrupted attempts.

The separate benchmark harness shares the fixed Cornell fixture and camera path with Lumen.
three.js r180 consumes the Rust export and the 240 Hz camera table. The timed browser path repeats
the same 20-second trajectory for 60 seconds, and both backends choose the same discrete pose at
a given elapsed time. The three capture times are 0, 6 and 14 seconds. Each capture uses a fresh
browser context. Lumen's first captured sample uses seed 43 after the setup frame and restarts
history at the captured pose. The settled image uses that same sample stream through 128 spp.

The configured 4× MSAA and static 3 × 3 PCF spotlight grid were verified in headed Chrome. A
separate 1,024-spp direct-only render calibrates one scalar on a neutral back-wall patch. The
Rust fixture exporter checks that every crop ray hits its intended floor or back-wall surface.
An independent rendered silhouette mask checks projection alignment at all three poses. See the
[research notes](docs/research.md#stage-7--comparison-methods) for why the lighting models,
timing boundaries and colour transforms were chosen.

## Reproduce

Use the tool and cache setup in the [README](README.md#run-the-webgpu-demo). Use a visible Chrome
window for reproducing the display-paced browser measurements. On macOS, the background native
command uses a process-scoped `caffeinate -i` wrapper for idle sleep. Avoid other GPU workloads
and use a consistent power source across each timing set. The scripts write to the SSK checkout.

```sh
cargo build --release --locked --features live --bin gpu-live --bin gpu-offline --bin benchmark_fixture
trunk build --release --locked --public-url /lumen/ --dist out/stage-7/serve/lumen
python3 scripts/fetch_sponza.py
python3 benchmarks/stage7_prepare.py prepare
python3 benchmarks/stage7_prepare.py references
python3 -m http.server 8767 --bind 127.0.0.1 --directory out/stage-7/serve
```

In a second terminal, run the following from the same checkout. The analysis requires NumPy,
Pillow and Matplotlib. The prepare script installs locked browser dependencies in the SSK cache.

```sh
stage7_url=http://127.0.0.1:8767/lumen/benchmark/
node benchmarks/stage7.mjs calibrate "$stage7_url"
python3 benchmarks/stage7_quality.py calibrate
stage7_light_scale=$(python3 -c 'import json; print(json.load(open("out/stage-7/calibration.json"))["light_scale"])')
node benchmarks/stage7.mjs calibrate "$stage7_url" out/stage-7 "$stage7_light_scale"
python3 benchmarks/stage7_quality.py verify-calibration
curl -fL https://hajim.rochester.edu/ece/sites/gsharma/ciede2000/dataNprograms/ciede2000testdata.txt -o out/stage-7/ciede2000testdata.txt
node benchmarks/stage7.mjs capture "$stage7_url"
python3 benchmarks/stage7_quality.py score
node benchmarks/stage7.mjs smoke "$stage7_url"
caffeinate -di node benchmarks/stage7.mjs measure "$stage7_url"
caffeinate -i python3 benchmarks/stage4.py --offscreen --profile sponza-800 --profile sponza-1280 --output out/stage-7/native-offscreen
python3 benchmarks/stage7_report.py
```

The report generator verifies the run hashes, raw event order, dimensions, backend and percentile
arithmetic before writing the comparison and the Stage 7 README section. At the same source
commit, repeat `stage7_prepare.py prepare` after rebuilding the browser bundle.
If a native attempt is interrupted, rerun the native command with `--resume` to retain completed
trials and append a new attempt with the same renderer source, fixture, and render target mode.
