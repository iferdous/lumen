# Stage 3 · GPU offline renderer

**Outcome.** A native Metal run produces linear samples that agree with the CPU reference, and
produces still images from the same WGSL integrator intended for live rendering. Allow 3–5 focused
workdays. Start from the [flattened BVH](03-stage-2-bvh.md) and
[CPU estimator](02-stage-1-math-and-cpu-path-tracer.md).

## Compute path

1. Initialize wgpu asynchronously and log the selected adapter, backend, limits and enabled features.
   Start with a gradient or packed-buffer sentinel kernel. Dispatch over odd dimensions as well as
   multiples of the workgroup size. Bounds-check out-of-range invocations and verify readback against
   known values.
2. Specify the ABI field by field. For example, a storage node can hold `min: vec3<f32>` at byte 0, a
   scalar at 12, `max: vec3<f32>` at 16 and a scalar at 28, for a 32-byte stride. Mirror offsets on
   the host explicitly, including struct alignment and trailing padding where needed. Compare field
   offsets, size, alignment and array stride with the WGSL declaration, including the separate rules
   for uniform bindings. Exercise multiple packed records in a sentinel test.
   [WGSL alignment and size](https://www.w3.org/TR/WGSL/#alignment-and-size)
3. Before allocation, check each binding, buffer and workgroup against device limits. Account for all
   buffer bytes separately. For example, a single 16-byte-per-pixel accumulation buffer at 1920×1080
   takes about 31.6 MiB. Use validated node and primitive indices, bounded traversal and a
   finite-value diagnostic. An out-of-range or overflow error should fail validation or surface as a
   diagnostic. Select conservative defaults that can run on browser adapters.
4. Port the camera, integer RNG, intersections, traversal, materials, explicit light sampling, bounce
   count and linear accumulation. Use the Stage 1 tuple seed and verify integer outputs exactly. Start
   with 8×8 workgroups. Test 16×16 only when supported and record whether it improves the Sponza
   workload.
5. Keep linear sum and sample count on the GPU. Batch offline dispatches to amortize submission
   overhead without requiring one long-running kernel. Copy the result into a staging buffer before
   mapping it. Use the same exposure and Reinhard transform as the CPU. Write linear values to sRGB
   surfaces when hardware provides the transfer. For a non-sRGB presentation format that expects
   encoded sRGB, apply the transfer explicitly. Verify PNG and live display agree on known colour
   patches.

## CPU/GPU agreement

- First compare identical camera rays, hit/miss, hit distance, stable primitive IDs for unique hits,
  stream values, and direct lighting for a few known visible and occluded cases. Add a packing test
  for materials and emitters as well as BVH nodes.
- Compare finite linear Cornell output at 400×300 and 64 spp. Use the same sample indices and seed
  before trying independent seeds. Report whole-image linear MAE and the mean in fixed floor, wall and
  shadow crops. Identify hit-boundary differences separately from a systematic lighting shift.
- Estimate the whole-image and regional noise scale using at least three independent CPU pairs at the
  same spp. Use the largest CPU-pair MAE as a diagnostic ceiling, with a documented numerical
  tolerance for near-zero cases. Investigate an above-ceiling matched CPU/GPU result, a consistent
  regional shift across seeds, or a failed deterministic probe before accepting the GPU port. The CPU
  is an independently testable implementation and can also contain bugs.
- Render and inspect Sponza at a modest preset after Cornell agrees. Save linear outputs, display
  images and diagnostic settings so differences can be reproduced.

## Acceptance and evidence

Keep the sentinel and layout results, analytic probes, parity report and stills. Measure GPU offline
Sponza at 1920×1080, 100 spp if loaded. Report wall time from first dispatch through completed
readback, plus separate setup and PNG timings. Keep one matched Cornell CPU/GPU workload. Preserve
actual metrics even when the [target](00-introduction.md#performance-targets) is missed. Proceed to
[Stage 4](05-stage-4-live-gpu-renderer.md) after the shared GPU integrator passes validation.
