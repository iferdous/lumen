# Stage 2 · BVH acceleration

**Outcome.** A CPU triangle BVH with a validated flat representation and a measured throughput
baseline. Allow 2–4 focused workdays. The [CPU tracer](02-stage-1-math-and-cpu-path-tracer.md)
supplies the brute-force reference and ray conventions.

## Build and traversal

1. Define an AABB per primitive and a node with either two child indices or a primitive range. Build a
   top-down median split along the largest centroid extent. Start with four triangles per leaf. Handle
   empty inputs, equal centroids, degenerate bounds and bounded depth explicitly. Import Sponza
   OBJ/MTL with a loader, document tessellation and transform, count and report rejected faces, and
   write a reproducible asset manifest. Treat materials as opaque and use supported diffuse colours
   with a documented fallback for missing MTL entries. Use a fixed procedural environment and, if
   needed, one registered emissive quad. Record the exact rig and whether texture and alpha maps were
   ignored. Built-in fixtures remain available without downloads.
2. Traverse with an explicit stack. For closest-hit, visit the nearer child first where useful and
   prune against the current best distance. For visibility, return on the first valid occluder within
   the bounded segment. Handle zero direction components and rays on slab boundaries explicitly.
   Define a stable primitive-ID rule for exactly equal closest hits, including pruning boundaries.
   Merge any directly tested spheres or emitters with the BVH result under the same distance rules.
3. Flatten nodes and triangle data for WGSL. Record node and primitive stride, leaf indexing, bounds,
   primitive IDs, maximum tree depth, worst-case traversal stack use, and memory in bytes. Validate
   indices and limits before upload. Require the GPU stack capacity to cover the builder's maximum
   pending stack entries. Keep a diagnostic for unexpected overflow.
4. Keep median as a baseline and try binned surface area heuristic (SAH) with 16 bins. Compare the
   best split with leaf cost, with a bounded fallback for invalid or unbalanced splits. Measure
   whether extra build time buys traversal savings. Practical cost depends on overlap, ray
   distribution and leaf work, and can approach a full scan.
   [PBRT BVH](https://pbr-book.org/4ed/Primitives_and_Intersection_Acceleration/Bounding_Volume_Hierarchies)
   ·
   [Aila, Karras and Laine](https://research.nvidia.com/publication/2013-09_quality-metrics-bounding-volume-hierarchies)

## Correctness and throughput

- Test flat and builder traversal against brute force on Cornell, a deterministic dense fixture, and
  the loaded full Sponza variant. Use 1,000 seeded rays per workload plus targeted primary, grazing,
  axis-aligned, inside-box and bounded visibility cases. Include purposeful hits and misses and report
  counts. Verify hit/miss, closest `t` with documented absolute and relative tolerances, primitive ID
  for unique hits, and the documented rule on exact ties. Include shared-edge and overlapping geometry
  cases.
- Verify that Cornell renders agree in linear space at a fixed seed with brute force and the BVH,
  including the shadow path. Exact agreement is expected for equivalent hits and operation order.
  Diagnose differences before raising any tolerance.
- Reuse one pre-generated Sponza ray corpus for all traversal timings. Exclude loading, building and
  ray generation from that measurement. Run the release build under the same thread count and
  settings. Report brute force, median and SAH if attempted, along with build time, primitive and node
  counts, depth, and buffer bytes. The throughput target is ≥10×. If throughput misses the target,
  profile box and triangle test counts in a separate instrumented pass.
- Render a Sponza still with the chosen BVH and record conditions. A bounded ray test provides the
  brute-force baseline and avoids requiring a full brute-force Sponza render.

## Acceptance

Require zero unexplained mismatches, a validated packed scene layout and at least one dense-scene
diagnostic. Keep Sponza timing pending if acquisition fails, with the generated dense-scene result
available under its own name. Record the chosen builder, measured trade-offs and follow-up before
[Stage 3](04-stage-3-gpu-offline-renderer.md).

The [Stage 2 benchmark](README.md#stage-2-bvh-and-sponza), [packed storage contract](docs/architecture.md#packed-storage-contract)
and [asset manifest](assets/crytek-sponza.json) record the implemented scene, measured traversal,
and layout for the next stage.
