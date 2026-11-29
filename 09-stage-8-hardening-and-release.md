# Stage 8 · Hardening and release

**Outcome.** A reproducible preview candidate, a tested public demo and evidence-backed portfolio
copy. Allow 2–3 focused workdays. Start from the
[benchmark artifacts](08-stage-7-benchmark-and-comparison.md).

The [preview release record](docs/stage-8-preview.md) documents the implemented checks and measured
limits. The [desktop dial study](docs/studio-lighting.md) applies the same renderer to product
lighting, and the [asset manifest](assets/README.md) covers distributed assets and their notices.
[Live demo](https://iferdous.github.io/lumen/) · [Public prerelease](https://github.com/iferdous/lumen/releases/tag/v0.1.0-preview.1)

## Release candidate checks

- Run the supported locked builds, format check, Clippy and tests. Confirm the CI matrix and actual
  native GPU and browser checks. Verify closest-hit and occlusion tests, pack/readback sentinels,
  accumulation resets, and the failure/fallback paths. For a convergence test, use reproducible
  batches or fixed tolerances, since individual sample counts may move a noisy estimate in either
  direction.
- Reproduce the essential native and browser builds from a clean checkout. Verify that the Cornell
  demo runs without external scene downloads. Test deployment subpaths, fallback assets, mobile
  readability and keyboard controls. Check supported desktop Chromium on the primary and second
  compatible devices.
- Confirm that every distributed asset and derived version has a source, author credit, applicable
  terms, and modification notices. Review the Pages payload as well as release attachments. Keep the
  code's licence decision separate from asset terms. MIT is the working first-party code licence
  choice.
- Keep the benchmark versioned by source commit and scene/setting IDs. Re-run affected workloads if
  code, workload or configuration changed. A release that changes only generated docs may cite the
  exact executable source commit instead of rerunning the same binary. Review all generated numbers
  and label pending or inconclusive rows.

## Public bundle

The repo README should open with a small image and live demo link, then show build and usage commands,
an architecture diagram, measurements with scope, and known limits. Include the scene/asset manifest
and platform matrix. Say what the preview supports, which material and lighting simplifications make
Sponza tractable, and how motion sampling trades accuracy for latency. Keep larger raw images and logs
in versioned storage or release attachments with a manifest.

Prepare a `v0.1.0-preview.1` release candidate. Include the demo URL, source commit, reproducible
commands, supported configurations, and known target misses in the release notes. Publish the tag,
release and portfolio update once the owner chooses to publish. Capture the resulting URLs and release
commit.

## Résumé drafts

Use completed capabilities and verified results. Keep full conditions in the linked benchmark or
project README, with the essential ones in the bullet.

- Built a path tracer in Rust and WGSL with a CPU reference, software-BVH GPU renderer and browser
  viewer. On an Apple [exact SoC], rendered [scene and variant] at [render extent] and [measured
  median FPS], at 1 spp during camera motion.
- Validated a flattened BVH against brute force on [measured workload and ray counts], then measured
  [speedup] on [scene] using the same ray corpus.
- Shipped an interactive WebGPU Cornell Box with a draggable emissive light and progressive rendering,
  and published a reproducible comparison with three.js under matched browser conditions.

Use the [interview appendix](10-appendix-interview-prep.md) to verify that each bullet connects to a
design choice, a test and an observable result. If benchmark targets were missed, write the result
with its conditions or describe the implemented capability and link to the benchmark.

## Acceptance

Retain the tested release candidate, CI and real-device results, demo checks, provenance, generated
benchmark pages, known limitations, and final résumé copy. Record publication status separately from
technical readiness.
