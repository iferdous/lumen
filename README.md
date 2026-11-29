# Lumen

Lumen is a Rust and WGSL path tracer for Apple Silicon and WebGPU-enabled browsers. Drag the
Cornell Box ceiling light to move shadows and change the colour bounced off nearby surfaces.
Full Crytek Sponza is the native scale workload.

**Current milestone · `v0.1.0-preview.1`.** Render an original desktop audio dial under two
softbox positions, or open the interactive Cornell Box to move the light yourself.
[Open the live demo](https://iferdous.github.io/lumen/) · [Preview release](https://github.com/iferdous/lumen/releases/tag/v0.1.0-preview.1) ·
[Product lighting study](docs/studio-lighting.md) · [Release verification](docs/stage-8-preview.md) · [Asset credits](assets/README.md)

![Lumen Metal Cornell Box at 400×300, 64 samples per pixel](benchmarks/results/cornell-stage-3.png)

Lumen rendered this image from its procedural interpretation of the Cornell Box. The benchmark
scene originated with Cornell University’s Program of Computer Graphics.
[Cornell Box history](https://bowers.cornell.edu/cornell-box)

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
