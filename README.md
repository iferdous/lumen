# Lumen

Lumen is a Rust and WGSL path tracer project for Apple Silicon and WebGPU-enabled browsers. The
planned demo is a Cornell Box with a draggable emitter. Full Crytek Sponza is the native scale
workload, and the browser comparison uses the same Cornell scene in Lumen and three.js.

**Status · Planning.** This repository contains the project direction, implementation roadmap,
benchmark protocol, and asset research. The renderer and performance measurements are pending.

Start with the [project direction](00-introduction.md). It defines the preview scope, decisions, and
performance targets. For the first build session, use the optional
[one-day Cornell Box spike](spike-cornell-box-cpu.md) or start with
[Stage 0](01-stage-0-environment-and-scaffold.md).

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
