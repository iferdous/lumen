# Lumen

Lumen is a **path tracer in Rust and WGSL** for comparing lighting setups and testing rendering code. It turns geometry, materials, a camera and an area light into rendered images. A Rust CPU reference checks the transport model. The WGSL renderer runs on native Metal and browser WebGPU.

**[Try the live demo](https://iferdous.github.io/lumen/)** · [Preview release](https://github.com/iferdous/lumen/releases/tag/v0.1.0-preview.1) · [Explore the engineering](docs/architecture.md)

Select **Start viewer** in desktop Chrome and drag the Cornell Box ceiling light. Watch the blocks’ shadows move, then let the image settle. Lumen changes the light origin in a 16-byte lane of its 240-byte tracing uniform, keeps the geometry and bounding-volume hierarchy (BVH) resident, and starts a fresh accumulation. The same WGSL shader handles GPU stills and both live viewers. [Light update and tests](07-stage-6-tiny-runtime-light-playground.md) · [Scene credits](assets/README.md)

The browser hosts the Cornell fixture. The native CLI also renders the dial and imports the prepared Sponza mesh.

## Preview a product shoot

Where should a softbox sit if the left side of a product needs to read clearly and the cast shadow should land on the right? Render two positions before setting up the physical rig.

![Two Lumen renders of the same audio dial with the softbox on opposite sides. Box A marks the left side of the knob. Box B marks the floor beside it.](benchmarks/results/showcase/studio.png)

*The model, camera and exposure are fixed. Watch the shadow cross the sweep and compare the same two pixel patches. These are Lumen Metal renders at 800 × 600 and 256 samples per pixel (spp).*

1. **Input.** The preset supplies an original procedural dial, matte materials and a rectangular emitter. Move its center from `x = −1.15` to `x = +1.15` with the light area and radiance fixed. [Scene source](src/scene/studio.rs)
2. **Trace.** At a diffuse hit, Lumen samples the emitter, tests the segment for blockers and weights visible samples by surface angles and inverse squared distance. A one-bounce diagnostic places patch B at **0.2143** with the left light and **0.0177** with the right light. Direct light accounts for most of the change. [Shader](shaders/trace.wgsl) · [Patch data and hashes](benchmarks/results/showcase/studio-patches.json)
3. **Use the result.** The full render adds subsequent bounces and writes a display PNG plus scene-linear PFM values. The left softbox brings out the knob’s left face and casts the shadow to the right.

| Same pixels in both renders | Softbox left | Softbox right |
|---|---:|---:|
| A · knob side | 0.07535 | 0.01557 |
| B · floor beside the base | 0.21596 | 0.01803 |

Values are relative luminance from linear RGB before tone mapping. The preset defines the inputs. The tracer computes visibility, shadows and indirect light. Matching a physical shoot would require measured lights, materials and camera response. [Study and independent seed runs](docs/studio-lighting.md)

<details>
<summary>Render the dial and reproduce the annotated output</summary>

Run from the repository root with Rust installed and a native GPU adapter. The published output was verified on Apple M3 Metal. The display PNG and linear PFM come from the same readback.

```sh
cargo build --locked --release --features gpu --bin gpu-offline
for side in left right; do
  target/release/gpu-offline --scene studio-dial --studio-light "$side" \
    --width 800 --height 600 --spp 256 --seed 42 --bounces 4 --samples-per-dispatch 16 \
    --output "out/showcase/studio/$side.png" --linear-output "out/showcase/studio/$side.pfm"
  target/release/gpu-offline --scene studio-dial --studio-light "$side" --view direct-only \
    --width 800 --height 600 --spp 256 --seed 42 --bounces 4 --samples-per-dispatch 16 \
    --output "out/showcase/studio/$side-direct.pfm"
done
```

With NumPy 2.2.6 and Pillow 11.3.0 installed, regenerate the annotated image and patch measurements.

```sh
python3 benchmarks/showcase_studio.py out/showcase/studio out/showcase/report
```

[Release evidence with the original linear renders](https://github.com/iferdous/lumen/releases/tag/v0.1.0-preview.1)

</details>

## Trace a large imported scene

![Path-traced image of the Crytek Sponza atrium with its open roof and rows of arches](benchmarks/results/showcase/sponza.png)

*The full Sponza mesh at 640 × 360 and 16 spp on Metal. The grain shows the cost of a small sample budget. The importer supplies diffuse OBJ material colours and Lumen adds the area light and sky.*

The example uses the full pinned McGuire OBJ and MTL to stress traversal through an atrium with fine architectural detail. Lumen triangulates the faces, scales coordinates by 0.01, and drops one zero-area triangle, leaving **262,266 imported triangles**. The native preset uses opaque diffuse material colours. © 2010 Frank Meinl, Crytek, OBJ preparation by Morgan McGuire. [Source, CC BY 3.0 and checksums](assets/crytek-sponza.json)

One CPU trace at pixel **(320, 270)** hits the floor **20.1455 m** from the camera. Its shadow ray has **26.1519 m** to the sampled emitter and finds a clear path. For red, the white floor has albedo 1, the light emits 6, the receiver cosine is 0.61276 and the directional PDF is 3.62383. The contribution is `1 × 6 × 0.61276 / (π × 3.62383) ≈ 0.32294`. That path yields linear RGB **(0.32294, 0.30680, 0.29065)**. The rendered pixel averages multiple paths. [Actual path log](benchmarks/results/showcase/sponza-path.txt)

<details>
<summary>Render Sponza and replay that pixel</summary>

The fetch script verifies the pinned archive and prepares the OBJ and MTL. The trace command runs on the CPU and prints one sample.

```sh
python3 scripts/fetch_sponza.py
cargo build --locked --release --features gpu --bin gpu-offline --bin cpu
target/release/gpu-offline --scene sponza --width 640 --height 360 --spp 16 \
  --seed 42 --bounces 3 --output out/showcase/sponza/sponza.png
target/release/cpu --scene sponza --width 640 --height 360 --spp 16 \
  --seed 42 --bounces 3 --traversal sah --trace-pixel 320 270 --sample 0
```

</details>

## What the acceleration buys

The surface-area heuristic (SAH) builds a flat BVH so a ray that misses a bounding box can skip every triangle inside. Both methods ran on one CPU thread of a 16 GB Apple M3 MacBook Air using the same Sponza asset. The query benchmark used the same 4,096 rays per query type. The render benchmark used 64 × 48 pixels, 1 spp, seed 42 and a three-bounce cap.

| Timing boundary | Brute force | Flat SAH BVH | Gain |
|---|---:|---:|---:|
| Closest-hit and bounded visibility queries, excluding build | 741 queries/s | 839,774 queries/s | 1,134× |
| CPU render phase, after scene setup | 25.776 s | 0.051 s | 507× |
| Full CLI process, including import, BVH build and PFM write | 25.977 s | 0.516 s | 50× |

All eight image runs wrote byte-identical linear PFMs. With SAH, import and hierarchy construction accounted for about **0.45 s** of the **0.52 s** whole-process median. The full native Metal Sponza fly-through reached **5.1 offscreen submissions/s** at 800 × 600 and 1 spp, below the 30 FPS target. [Raw query trials](benchmarks/results/stage-2-m3.json) · [Raw CLI trials](benchmarks/results/showcase/sponza-cpu.json) · [Matching PFM](benchmarks/results/showcase/sponza-cpu.pfm) · [Full-scale GPU timings](benchmarks/results/stage-7/comparison.md#sponza-background-timing)

Lumen and three.js r180 WebGL2 both had **16.70 ms** median submission intervals on the same 800 × 600 Cornell path in Chrome on the M3. Three.js had fewer intervals above 25 ms and lower error on all three floor patches at Lumen’s tested one-sample budget. Lumen at 128 spp had the lowest measured error in every tested region against its high-sample finite-depth reference. [Matched images, full tables and reproduction](benchmarks/results/stage-7/comparison.md) · [Raw timing traces](benchmarks/results/stage-7/raw-timings.zip)

<details>
<summary>Reproduce the CPU comparison and check the renderer</summary>

The query table reports five trials per method, with build and packing excluded. The full-process table uses medians of four runs per method in alternating order and excludes compilation and asset download. The query run used battery power. The CLI run used AC power.

```sh
python3 scripts/fetch_sponza.py
cargo build --locked --release --bin cpu --bin bvh_bench
target/release/bvh_bench --rays 4096 --trials 5 --output out/showcase/queries
python3 benchmarks/showcase.py

cargo test --locked --features live --all-targets
cargo test --locked --features live --lib gpu -- --ignored --nocapture
```

The Metal checks cover packed records, closest hits, bounded visibility, readback and accumulation resets. A matched 400 × 300 Cornell render at 64 spp had a maximum whole-image linear RGB mean absolute error of 1.08 × 10⁻⁷ between CPU and GPU across three seeds. [CPU/GPU parity protocol](04-stage-3-gpu-offline-renderer.md#implemented-and-verified) · [Platform coverage](docs/stage-8-preview.md)

</details>

<details>
<summary>Viewer setup, architecture, and full milestone reports</summary>

## Run the WebGPU demo

Open the [hosted Cornell Box](https://iferdous.github.io/lumen/) and select **Start viewer**.
To build the same demo locally, set the Rust cache environment under [Run the CPU reference](#run-the-cpu-reference)
and serve the bundle at the same subpath used by GitHub Pages.

```sh
bash scripts/install_web_tools.sh
export PATH="$PWD/.cache/bin:$PATH"
trunk build --release --locked --public-url /lumen/ --dist out/stage-6/serve/lumen
python3 -m http.server 8766 --bind 127.0.0.1 --directory out/stage-6/serve
```

Open [the local demo](http://127.0.0.1:8766/lumen/) and select **Start viewer**. Drag the ceiling
light, or open **Move light** for directional controls and **Reset light**. With the image
focused, Shift + arrow keys move the light and L resets it. Drag elsewhere or use the arrow
keys to look around. WASD and Q/E move the camera, Space toggles surface normals, and R
resets the camera. Touchscreens can also use the **Move camera** disclosure. **Render settings**
holds render scale, surface normals and diagnostics. The default film scale is 75% and the idle
cap is 128 samples per pixel.

The fixed emitter scene is available at `/lumen/?scene=cornell`. Its benchmark uses `?benchmark=1`.
GitHub Actions builds the bundle on each push. Public deployment has a separate workflow
input. Serve the folder over HTTPS or on localhost for WebGPU. The still is available in browsers
without WebGPU. [Stage 5 verification](06-stage-5-web-demo.md#implementation-and-verification)

## Renderer architecture

```mermaid
flowchart LR
    S[Procedural scene or native Sponza import] --> B[Rust BVH builder]
    B --> C[CPU reference]
    B --> P[Packed scene buffers]
    P --> G[WGSL path tracer]
    G --> O[Native PNG and linear PFM]
    G --> V[Native and Cornell WebGPU viewers]
```

The live viewers clear accumulation on camera or light changes, use one sample per moving frame,
and refine the settled view. The preview supports opaque diffuse surfaces, perfect mirrors and
emission. The Sponza import uses opaque diffuse `Kd` values with an added area light and sky.
[Rendering conventions and buffer layout](docs/architecture.md)

<!-- stage7:start -->
## Stage 7 renderer comparison

At 800 × 600 on the Apple M3, median Cornell submission intervals were **16.70 ms** in
Lumen WebGPU and **16.70 ms** in three.js r180 WebGL2. The comparison separates display
pacing from GPU work and includes matched captures against an offline reference. The full native
Sponza workload reached **5.1 offscreen submissions/s** at 800 × 600 and **2.7** at 1280 × 720.
[Comparison and side-by-side renders](benchmarks/results/stage-7/comparison.md) ·
[Raw timing traces](benchmarks/results/stage-7/raw-timings.zip)
<!-- stage7:end -->

## Stage 5 browser benchmark

Chrome 158.0.8127.88 on the Apple M3 ran three 60-second Cornell fly-throughs at
800×600, with one sample per moving frame and a three-bounce cap. The median submitted
frame interval was **16.70 ms** in all three trials. The per-run p95 ranged from
**17.80 to 33.60 ms**. The benchmark records browser frame pacing.

On unthrottled localhost with the browser HTTP cache disabled, the initial page transferred
**191 KiB**. Starting WebGPU brought the total to **501 KiB**. Click to the first completed
GPU frame took **126–160 ms** across the three cold page contexts.
[Run manifest](benchmarks/results/stage-5-m3.json) · [Original live viewer](benchmarks/results/lumen-web-live.png) ·
[Original static fallback](benchmarks/results/lumen-web-fallback.png)

## Run the native viewer

Open the project checkout on SSK and set the cache environment under [Run the CPU reference](#run-the-cpu-reference).
Run `python3 scripts/fetch_sponza.py` once to use Sponza.

```sh
cargo build --locked --release --features live --bin gpu-live
target/release/gpu-live
target/release/gpu-live --scene cornell-playground
target/release/gpu-live --scene sponza
```

| Control | Action |
|---|---|
| Left mouse drag | Drag the ceiling light in the playground, or look around when dragging elsewhere |
| W/A/S/D | Move across the horizontal plane |
| Q/E | Move down or up |
| Space | Toggle normals |
| R | Return to the scene's starting camera |
| 1 / 2 / 3 | Cornell / Sponza / Cornell light playground |
| Arrow keys / L | Move / reset the light in the playground |
| [ / ] | Narrow or widen the vertical FOV |
| I | Toggle next-event estimation and BSDF-only rendering |
| T | Toggle full and half internal resolution |
| − / = | Lower or raise display exposure |
| Esc | Close |

The title shows the actual internal resolution, spp and recent frame interval. The default film
is 800×600 and the idle cap is 256 spp. Resizing the window scales the film to fit. Use
`--width`, `--height` and `--cap` to set a different starting workload.

## Stage 4 native motion benchmark

Measured on the 16 GB Apple M3 MacBook Air using Metal and macOS 26.6.2, on battery with Low
Power Mode off. Each workload ran three times, with 10 seconds of warm-up and 60 seconds of
motion, one sample per pixel per frame and a three-bounce cap. The 2× Retina window used
the same physical pixel count as the film, and reported a 60 Hz monitor and `Immediate` present
mode. Cornell's submitted frame intervals clustered around the refresh period.

| Workload | Median interval | Median-derived FPS | Per-run p95 range | Median GPU compute |
|---|---:|---:|---:|---:|
| Cornell 800×600 | 16.68 ms | 59.94 | 17.15–33.26 ms | 8.43 ms |
| Sponza 800×600 | 150.61 ms | 6.64 | 161.89–169.02 ms | 98.91 ms |
| Sponza 1280×720 | 268.36 ms | 3.73 | 295.60–302.69 ms | 100.12 ms |

Each median is the median of the three run medians. Timestamps for GPU compute are separate
from submitted frame intervals. Both Sponza presets missed 30 FPS. Their median compute
passes alone exceeded the 33.33 ms frame budget.
[Run manifest](benchmarks/results/stage-4-m3.json) ·
[Reproduction and validation](05-stage-4-live-gpu-renderer.md#implementation-and-verification)

## Run the GPU offline renderer

Run from the SSK checkout. Set the cache environment shown in the CPU instructions below to
keep toolchain files and outputs on the drive.

```sh
cargo build --locked --release --features gpu --bins
target/release/gpu-offline --sentinel
target/release/gpu-offline --scene cornell --width 400 --height 300 --spp 64 \
  --output out/stage-3/cornell.png --linear-output out/stage-3/cornell.pfm
target/release/gpu-offline --scene studio-dial --studio-light right --spp 256 --bounces 4
```

`--view normals`, `--view primitive-id` and `--view direct-only` select diagnostic views.
The CLI logs native adapter capabilities, enabled device limits, buffer sizes, and separate
timings for import, setup, sampling and readback, decode and encoding.

To reproduce the stage benchmark, fetch the pinned OBJ and run the harness with the release
binaries built above. It leaves the PFMs, PNGs, logs and JSON in `out/stage-3/measured/`.

```sh
python3 scripts/fetch_sponza.py
PYTHONDONTWRITEBYTECODE=1 python3 benchmarks/stage3.py
cargo test --locked --features gpu --lib gpu -- --ignored --nocapture
```

## Stage 3 Metal benchmark

Measured on a 16 GB Apple M3 MacBook Air using Metal, macOS 26.6.2, Rust 1.95.0 and wgpu
30.0.2. The release runs used a three-bounce cap and next-event estimation. The Mac was on
battery with Low Power Mode off. The [run manifest](benchmarks/results/stage-3-m3.json)
records the source revision, each trial and the image hashes.

Cornell at 400×300 and 64 spp took a median of 0.133 s on the GPU through mapped readback, and
1.260 s on the eight-thread CPU reference through render validation. Across three matched seeds,
the maximum whole-image linear RGB MAE was 1.08×10⁻⁷. Independent CPU pairs varied by
0.00759–0.00770 MAE at the same sample count. All fixed regions passed the linear checks.
[Parity protocol and diagnostics](04-stage-3-gpu-offline-renderer.md#implemented-and-verified)

Full Sponza at 1920×1080 and 100 spp took **60.22 s median through mapped readback** across
three release-build trials (58.92–63.96 s). The under-10-second target remains open.

| Phase | Median |
|---|---:|
| Load and prepare scene | 0.197 s |
| Request device, build and upload BVH, create pipeline and staging | 0.245 s |
| Dispatch through mapped readback | 60.220 s |
| First-to-last GPU pass interval, included in the row above | 60.198 s |
| Decode and validate mapped samples | 0.019 s |
| Write PNG | 0.075 s |

The 800×600, 24-spp workgroup sweep measured 2.002 s for 8×8 and 1.925 s for 16×16,
with three trials per group and identical PNGs. The 1080p runs used 16×16, selected by the
sweep median. The CLI keeps 8×8 as its default. At 1080p the accumulation alone occupies
31.64 MiB. The staging copy uses another 31.64 MiB plus timestamp and diagnostic words.
The timing points to the GPU pass interval as the first place to profile.
[Research and profiling notes](docs/research.md#stage-3--gpu-decisions-and-validation)

## Run the CPU reference

Run these commands from the checkout on SSK to keep the pinned Rust 1.95.0 toolchain, dependency
cache, and render outputs on the drive.

```sh
mkdir -p .cache/tmp
export RUSTUP_HOME="$PWD/.cache/rustup" CARGO_HOME="$PWD/.cache/cargo" TMPDIR="$PWD/.cache/tmp"
cargo run --locked --release --bin cpu -- --width 400 --height 300 --spp 16 --output out/cornell.png
```

Use `--threads 1` for a serial reference, `--integrator bsdf` to disable explicit light samples, and
`--view normals`, `--view primitive-id` or `--view direct-only` for diagnostics. Use
`--trace-pixel 130 570 --sample 0` with the 800×600 preset to inspect one path. The
`--help` output lists the available scene, output and sampling options.

## Stage 2 BVH and Sponza

Use `--traversal median`, `--traversal sah` or `--traversal brute-force` to select the query
path. Sponza defaults to SAH. Prepare the pinned scene and run the release harness from the repo.

```sh
python3 scripts/fetch_sponza.py
cargo build --locked --release --bins
target/release/bvh_bench --rays 4096 --trials 5 --output out/stage-2
target/release/cpu --scene sponza --width 800 --height 600 --spp 100 --threads 8 --output out/stage-2/sponza.png
```

The harness also supports `--skip-sponza` for Cornell and a generated dense fixture with no
external assets. The raw ray corpus, packed buffers, validation output and renders live in
`out/stage-2/` on SSK.

On the Apple M3, each single-threaded release trial used the same 4,096 rays for closest-hit
queries and for bounded visibility queries. There were five trials per method. The combined rate
uses the sum of the two median query times and excludes import, build, and packing. [Measured source
revision `e7a0b1a`](https://github.com/iferdous/lumen/commit/e7a0b1a15a772282a78fb8aeac5e60ca13698869) · [Run manifest](benchmarks/results/stage-2-m3.json)

| Method | Closest-hit queries/s | Visibility queries/s | Combined queries/s | Combined speedup |
|---|---:|---:|---:|---:|
| brute-force | 626 | 906 | 741 | 1.00× |
| median-flat | 275,098 | 759,292 | 403,870 | 545.25× |
| sah-flat | 593,935 | 1,432,857 | 839,774 | 1,133.75× |

SAH produced 2.08× the median builder's combined throughput.
Its build took 185.7 ms and its two packed buffers use 24.84 MiB.
The median build took 72.7 ms and uses 24.02 MiB.
SAH's packed traversal needs at most 26 stack entries on this scene.
[Packed storage contract](docs/architecture.md#packed-storage-contract)

Both builders and packed traversal agreed with brute force on 3,045 validation rays across Cornell,
the generated 12,288-triangle mesh, and Sponza. All three Cornell paths produced identical linear
PFMs and ray counts at 800×600 and 100 spp, and the PFM also matched Stage 1 byte for byte.
The 36-triangle Cornell fixture keeps brute force as its default.

Sponza loaded 262,266 mesh triangles after filtering one collinear face. Lumen's emitter adds two
more triangles. The 800×600, 100-spp still rendered in 199.58 s using
eight threads and SAH. The preview uses opaque diffuse materials and Lumen's own sky, emitter,
and camera. [Sponza still](benchmarks/results/sponza-stage-2.png)

Scene credit goes to Frank Meinl and Crytek, with OBJ preparation by Morgan McGuire.
[Asset manifest and CC BY 3.0 terms](assets/crytek-sponza.json)

## Stage 1 benchmark

The [run manifest](benchmarks/results/stage-1-m3.json) records the source commit, machine, settings,
three timing runs per thread count, separate encoding times, ray counts, floor crop values, and the
matching image hashes. Re-run the harness using an optimized binary. It writes its artifacts to
`out/stage-1/`.

```sh
cargo build --locked --release --bin cpu
python3 benchmarks/stage1.py --threads 8 --runs 3
```

On the Apple M3, the native ARM64 release build rendered Cornell at 800×600, 100 spp and a
three-bounce cap. Times are medians of three runs on battery power. The source revision is
[`6733d2b`](https://github.com/iferdous/lumen/commit/6733d2b44563d11ca6f5eafd57698d1683f638fe).

| CPU configuration | Median render time | Planning target |
|---|---:|---:|
| 1 thread | 34.52 s | <60 s |
| 8 threads | 11.31 s | <15 s |

The parallel render was 3.05× as fast. All six PNGs had the same SHA-256. A separate
instrumented run measured 18.20 million ray queries/s across primary, continuation,
and visibility rays.

Both matched linear floor crops passed the colour-bleed check. Subtracting the direct-only render
from the full render gave mean RGB increments of `(0.0429, 0.0147, 0.0117)`
at the left floor and `(0.0244, 0.0369, 0.0136)` at the right floor.
The test suite also checks emission, visibility, independent BSDF-only and explicit-light estimates,
and deterministic output across thread counts.

Start with the [project direction](00-introduction.md) for the preview scope and performance
targets. The [one-day Cornell Box spike](spike-cornell-box-cpu.md) provides a smaller learning
exercise alongside the implemented CPU stage.

## Build order

| Stage | Document | Evidence to keep |
|---|---|---|
| 0 | [Environment and scaffold](01-stage-0-environment-and-scaffold.md) | Locked toolchain, local and CI results, asset plan |
| 1 | [CPU path tracer](02-stage-1-math-and-cpu-path-tracer.md) | Cornell still, lighting tests, CPU timings |
| 2 | [BVH acceleration](03-stage-2-bvh.md) | Brute-force agreement, throughput and memory results |
| 3 | [GPU offline renderer](04-stage-3-gpu-offline-renderer.md) | CPU/GPU parity report, GPU stills and timings |
| 4 | [Native live viewer](05-stage-4-live-gpu-renderer.md) | Motion capture, accumulation tests, fixed-resolution timings |
| 5 | [Web demo](06-stage-5-web-demo.md) | Hosted Cornell viewer, static fallback, browser test matrix |
| 6 | [Light playground](07-stage-6-tiny-runtime-light-playground.md) | Movable emitter, before/after renders, drag test and recording |
| 7 | [Benchmark and three.js comparison](08-stage-7-benchmark-and-comparison.md) | Raw runs, converged references, generated comparison |
| 8 | [Hardening and release](09-stage-8-hardening-and-release.md) | Release candidate, tested demo, publication decision and evidence-backed résumé bullets |

Use the [renderer and debugging guide](use-cases.md) during implementation, the
[research notes](docs/research.md) for source and asset decisions, and the
[interview appendix](10-appendix-interview-prep.md) once there is evidence to discuss.

## How to use the handoff

Each stage lists prerequisites, acceptance checks, and evidence. Carry unresolved decisions and target
misses to the next milestone report. Correctness failures block work that relies on the failing
component. Keep the repo README and architecture notes aligned with the evidence as implementation
progresses.

The original handoff refers to a November 25 scope memo named `gpu-renderer-project-scope.md`. That
memo was unavailable in the supplied folder and companion archive. This edition uses the supplied
handoff as its baseline and calls out proposed scope decisions in the introduction.

</details>
