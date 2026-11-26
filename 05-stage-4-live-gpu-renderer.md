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
