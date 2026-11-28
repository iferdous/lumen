# Stage 4 · Native live GPU renderer

**Outcome.** A native viewer reuses the validated WGSL tracer, allows camera movement, and
progressively cleans up when the view is still. Fixed-resolution Cornell and Sponza runs establish the
first native motion baseline. Allow 3–5 focused workdays.

## Viewer

- Use winit for the native window and viewport events. Verify zero-size, minimize, restore and resize
  paths. Reconfigure a lost/outdated surface, skip temporary acquisition timeouts, and report
  unrecoverable adapter/device failures. Drive projection from the actual internal render aspect and
  keep surface and internal pixel extents separate, especially on Retina displays.
- Default controls are mouse drag to look, WASD to move, Q/E for vertical movement, Space for normals
  and R to reset. Clamp pitch and use elapsed time for movement. Display scene, actual internal
  resolution, sample count and recent frame time in the title bar or a small overlay.
- Dispatch one camera sample per pixel per moving frame and present from the accumulated linear image.
  Reset radiance history when camera, projection, scene, emitter, integrator mode or internal extent
  changes. After the next traced frame the count is 1. Exposure-only changes in the display pass can
  reuse linear history. For stationary frames, add one sample per dispatch up to a stated cap. Derive
  RNG stream IDs from a sequence that advances across resets so motion does not repeat the same random
  pattern.
- Test camera movement, rotation, FOV, scene changes, normals mode, target resize and the Stage 6
  emitter hook through the same invalidation path. Verify that a stationary frame can reach 2 spp
  after a reset. Inspect a moving then stationary recording for ghosting and visible convergence.
- Start with a fixed resolution. Optional dynamic resolution can use 100% and 50% internal scale with
  sustained thresholds and a cooldown. Display the actual scale, reset history on target replacement,
  and test using fake frame times. Keep the fixed-resolution measurement mode independent of this
  behavior.

## Measurement

Use a versioned 60-second camera path per scene. Keep the internal resolution fixed at 800×600, with a
separate 1280×720 Sponza stretch run. Use the three-bounce baseline and 1 spp per moving frame. Record
surface extent, window scale, present mode, display refresh and GPU adapter. Request uncapped native
presentation when supported and log the actual mode. Keep display-paced results labelled if capped.
Use release builds, warm up first, then retain raw frame intervals and report median and p95. If GPU
timestamps are supported, capture them separately from wall-clock frame intervals.

Capture a short Cornell or Sponza fly-through with the actual resolution and spp visible. Use
[Stage 7](08-stage-7-benchmark-and-comparison.md) for the full repeatable protocol and
[project direction](00-introduction.md#performance-targets) for target values.

## Acceptance

The viewer resizes and recovers, accumulation resets and resumes correctly, the controls work, and
evidence includes a fixed-resolution Cornell run. Run the full Sponza workload when available and
report any target miss with the first measured bottleneck or a bounded profiling plan. A Sponza target
miss leaves the Cornell [web demo](06-stage-5-web-demo.md) viable. Claims about Sponza depend on its
own measured run.

## Implementation and verification

- `gpu-live` calls the same WGSL integrator, packed geometry and display transfer used in Stage 3.
  Regular interactive rendering presents directly from the GPU. Film resize replaces the
  accumulation buffer while retaining the geometry, materials and pipeline.
- The title reports the current internal resolution, view, spp and recent frame interval.
  The film starts at 800×600 and is fixed through window and monitor changes. The user can
  explicitly halve both film dimensions with T. The benchmark locks its film extent.
- A real Retina window was exercised at 2× scale. A 400×300 film first presented to an 800×600
  surface. Physical resize preserved history. Minimize suspended rendering. Restore and
  surface recreation resumed submissions. The zero-size test exercised the viewer's guarded
  resize path, and the recreation test called the recovery path directly.
- Native keyboard and pointer events exercised movement, look, reset, FOV, exposure, normals,
  the integrator toggle, film scale and both scene selections. An offline Cornell rerun produced
  the same linear PFM bytes as Stage 3.
- Hardware readback verified sample counts and finite pixels after camera translation, rotation,
  FOV changes, normals, integrator changes, film resize, scene changes and emitter replacement.
  Exposure kept history, the cap held, and a reset advanced the seed. The moved emitter's
  first frame agreed exactly with a fresh renderer at that light position and seed.
- The [native motion benchmark](README.md#stage-4-native-motion-benchmark) completed all
  nine runs with no skipped acquisitions. Sponza missed the 30 FPS target at both resolutions.
  The [profiling notes](docs/research.md#stage-4--native-presentation-and-motion) record the
  initial Metal queue timeout, the bounded submission and drain change, and the next
  compute investigation.
- The Cornell recording used 1 spp on all 60 moving frames. Its next frame reached 2 spp,
  and the final frame reached 121. Geometry stayed aligned at the stopped pose while noise
  decreased. At the stopped pose, the fixed wall crop's display RGB RMSE to the 121-spp frame
  fell from 0.0665 at 1 spp to 0.00633 at 64 spp. The comparison uses checkpoints from the
  same accumulation history. [Settled frame](benchmarks/results/cornell-stage-4.png) ·
  [Capture evidence](benchmarks/results/stage-4-capture.json)

The [window exercise](benchmarks/results/stage-4-window.json) and
[run manifest](benchmarks/results/stage-4-m3.json) are checked in. The raw timing JSON,
rendered frames and annotated clip are on SSK under `out/stage-4/`.

### Reproduce

```sh
cargo build --locked --release --features live --bin gpu-live
cargo test --locked --features live --lib gpu -- --ignored --nocapture
target/release/gpu-live --width 400 --height 300 --verify-window out/stage-4/window.json
python3 scripts/fetch_sponza.py
PYTHONDONTWRITEBYTECODE=1 python3 benchmarks/stage4.py
target/release/gpu-live --record out/stage-4/cornell-motion
python3 benchmarks/stage4_clip.py out/stage-4/cornell-motion out/stage-4/cornell-motion.mp4
```

The native timing harness needs the visible window for its runs. It records intervals between
consecutive `Queue::present` returns and asynchronous GPU compute-pass timestamps. Each run
warms up for 10 seconds before a 60-second replay. The capture command writes actual surface
frames and sample-count metadata. The overlay script uses Pillow and FFmpeg to label them and
encode a 24 FPS clip, independently of the timing measurements.
