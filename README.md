# Lumen

Lumen is a Rust and WGSL path tracer project for Apple Silicon and WebGPU-enabled browsers. The
planned demo is a Cornell Box with a draggable emitter. Full Crytek Sponza is the native scale
workload, and the browser comparison uses the same Cornell scene in Lumen and three.js.

**Current milestone · Stage 2.** The CPU tracer includes median-split and binned SAH BVHs,
validated flat storage records, and the full McGuire Sponza scene. Cornell stays available as the
zero-download reference. [Architecture and rendering conventions](docs/architecture.md)

![Lumen CPU Cornell Box at 800×600, 100 samples per pixel](benchmarks/results/cornell-stage-1.png)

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
