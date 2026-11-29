# Stage 7 · Cornell renderer comparison

Lumen and three.js submitted near 60 frames per second at 800 × 600 on the tested Apple M3 and
60 Hz display. The browser medians describe display-paced throughput. Lumen at 1 spp scored closer to the reference on both full-frame metrics at all three poses. At 128 spp, accumulation tightened agreement on all three frames.

## Cornell browser timing

| Workload | Runs | Median interval | Submissions/s | Run median range | Per-run p95 |
|---|---:|---:|---:|---:|---:|
| Lumen WebGPU | 3 | 16.70 ms | 59.9 | 16.70–16.70 ms | 17.70 / 17.60 / 17.50 ms |
| three.js r180 WebGL2 | 3 | 16.70 ms | 59.9 | 16.70–16.70 ms | 17.60 / 17.50 / 17.50 ms |

Each trial measures 60 seconds after a 10-second warm-up. Multi-run medians use the median of
each trial's median. Browser runs alternated order in headed Chrome 158.0.8127.88 at
800 × 600 canvas and film at DPR 1. Browser intervals use successive submissions.

Intervals longer than 25 ms totalled 68 for Lumen and 1
for three.js across the three runs per renderer. The median of the three WebGL GPU query medians was 2.87 ms for a separate render with cached shadow maps. The selected Chrome WebGPU setup
provided no usable timestamp query samples. [Verified manifest](manifest.json) · [Raw timing traces and commands](raw-timings.zip)

| Renderer | Median cold setup | Median harness transfer |
|---|---:|---:|
| Lumen WebGPU | 74.9 ms | 378.5 KiB |
| three.js r180 WebGL2 | 94.3 ms | 846.3 KiB |

Cold setup covers renderer initialization, shader and pipeline setup, and first GPU completion.
Transfer counts in the benchmark harness use Resource Timing with Chrome's HTTP cache disabled.

## Sponza background timing

| Workload | Runs | Median interval | Submissions/s | Run median range | Per-run p95 |
|---|---:|---:|---:|---:|---:|
| Sponza 800 × 600 | 3 | 196.08 ms | 5.1 | 195.13–197.43 ms | 217.60 / 209.64 / 232.90 ms |
| Sponza 1280 × 720 | 3 | 374.26 ms | 2.7 | 346.42–390.34 ms | 368.09 / 400.18 / 418.97 ms |

Three 60-second trials per resolution ran the native Metal renderer into an offscreen texture.
Each run used the versioned camera path, one sample per submitted frame, and the full asset
with 262,266 imported mesh triangles plus two emitter triangles. The clocks are GPU queue
submission returns and tracing-pass GPU timestamps.

Offscreen rates were 5.1 and 2.7 submissions per second. Median GPU tracing times
were 183.81 and 359.97 ms, above the 33.33 ms budget of a 30 FPS renderer.
[Earlier offline Sponza render](../sponza-stage-3.png)

![Browser and offscreen cumulative submission timing distributions](frame-intervals.png)

### Earlier Sponza window observations

One window trial per resolution passed before window visibility interrupted that series. These
intervals use presentation returns. Rejected attempts are preserved in the raw archive.

| Workload | Median presentation interval | p95 |
|---|---:|---:|
| Sponza 800 × 600 | 176.24 ms | 193.23 ms |
| Sponza 1280 × 720 | 315.56 ms | 332.07 ms |

[Stage 4 three-trial window comparison](../../../README.md#stage-4-native-motion-benchmark)

## Matched captures

| Camera | three.js | Lumen 1 spp | Lumen 128 spp | Reference |
|---|---|---|---|---|
| Center · 0 s | ![center, three.js](center-three.png) | ![center, one sample](center-lumen-1.png) | ![center, 128 samples](center-lumen-128.png) | ![center, offline reference](center-reference.png) |
| Right · 6 s | ![right, three.js](right-three.png) | ![right, one sample](right-lumen-1.png) | ![right, 128 samples](right-lumen-128.png) | ![right, offline reference](right-reference.png) |
| Left · 14 s | ![left, three.js](left-three.png) | ![left, one sample](left-lumen-1.png) | ![left, 128 samples](left-lumen-128.png) | ![left, offline reference](left-reference.png) |

Both browser renderers used the same exported 36 triangles, black background, linear-sRGB
reflectance and vertical camera field of view. They shared the 240 Hz quantization of the
60-second camera path. All three silhouette checks exceeded 99.96% intersection over union.

three.js used roughness 1, metalness 0 and 4× MSAA. A 3 × 3 grid of spotlights covers the
emissive panel. The grid uses cached 1,024 × 1,024 PCF maps for the two blocks. The convex shell
receives light and block shadows. It cannot block an interior segment between the light and a
receiver, so the shell is excluded as a caster to remove self-shadowing artifacts. A single
light multiplier of 1.176257 was frozen after matching mean linear
luminance on the center back-wall crop against a direct-only 1,024-spp render. Residual was
0.011%. The raster lighting contains direct estimates
and a dielectric specular term. Lumen estimates diffuse interreflection as well.
[Scene export](cornell-fixture.json) · [three.js spotlight](https://threejs.org/docs/pages/SpotLight.html) · [RectAreaLight limits](https://threejs.org/docs/pages/RectAreaLight.html)

## Image quality

Cells show **PSNR in dB / mean ΔE₀₀**. Higher PSNR and lower ΔE₀₀ mean closer agreement with
the finite-depth Lumen reference.

| Pose | Region | three.js | Lumen 1 spp | Lumen 128 spp | Independent reference ΔE₀₀ |
|---|---|---:|---:|---:|---:|
| Center | full | 25.85 / 9.49 | 27.19 / 7.32 | 47.56 / 0.81 | 0.288 |
| Center | floor | 40.02 / 2.92 | 29.29 / 6.10 | 49.29 / 0.79 | 0.323 |
| Center | back wall | 27.75 / 3.28 | 24.10 / 5.65 | 44.14 / 0.70 | 0.331 |
| Right | full | 26.65 / 7.49 | 28.25 / 6.31 | 48.36 / 0.72 | 0.260 |
| Right | floor | 40.81 / 4.28 | 30.19 / 6.68 | 50.28 / 0.84 | 0.328 |
| Right | back wall | 28.30 / 7.84 | 25.06 / 8.51 | 44.82 / 0.95 | 0.376 |
| Left | full | 25.49 / 9.13 | 26.92 / 6.95 | 47.16 / 0.76 | 0.270 |
| Left | floor | 40.09 / 2.02 | 27.98 / 5.85 | 47.84 / 0.79 | 0.336 |
| Left | back wall | 19.96 / 15.54 | 24.63 / 8.85 | 44.76 / 0.99 | 0.385 |

The reference averages two independent 4,096-spp linear streams per pose and uses Lumen's
three-bounce next-event integrator. Each image uses exposure 1, channelwise Reinhard and
8-bit sRGB. Evaluation decodes sRGB to bounded linear RGB with unit peak for PSNR. For ΔE₀₀,
linear sRGB becomes D65 XYZ, Bradford-adapted D50 XYZ, then CIELAB. All 34 published
CIEDE2000 cases passed. The full image includes the black opening margins. Floor and wall
patches share exact pixels across methods at each pose, with the corresponding first-hit surface
checked before capture. Each comparison also evaluates the two individual reference streams.
The manifest marks a ranking inconclusive when its gap is smaller than the stream disagreement
or when the stream rankings disagree.
[W3C Color 4 conversions](https://www.w3.org/TR/css-color-4/#color-conversion-code) · [Sharma et al. validation](https://hajim.rochester.edu/ece/sites/gsharma/ciede2000/)

At 1 spp, three.js led on both metrics in 3 of the three floor crops and 2 of the three back-wall crops. Its direct shading is stable at each isolated pose. Lumen's moving 1-spp
frames contain grain and can converge in place. The reference shares Lumen's transport policy,
so the scores measure agreement with that model.

## Scope

- **Browser Sponza** — The browser bundle contains Cornell. A matched browser Sponza importer and material fixture are outside this comparison.
- **three.js WebGPU** — The pinned baseline uses WebGL2. A WebGPU row requires its own backend verification and feature settings.

Browser renderer source commit `db0e0b206457db2d2d350c4244d48771e570db89`. Offscreen renderer source commit `a49d2a3c6c26213b49093ec11cdde11196446bec`. The six full linear references, calibration files, captures and rejected trials are retained on SSK under `out/stage-7/`. [Reproduction commands](../../../08-stage-7-benchmark-and-comparison.md#reproduce)
