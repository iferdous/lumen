# Lumen interview preparation

Use this as a set of prompts. For every shipped claim, identify the design decision, the test that
would fail if it were wrong and the result you actually observed.

## Explain the renderer

**How does one ray find a triangle?** Write `O + tD = (1−u−v)v0 + uv1 + vv2`. Solve for `t, u, v` with
Möller–Trumbore, then check determinant, barycentric bounds and distance. Demonstrate with numbers
from a unit test. Mention how two-sided hits, winding and the outgoing normal affect lighting.

**What makes this a path tracer?** Ray tracing is the broad technique of finding interactions along
rays. Path tracing uses randomly sampled light-transport paths to estimate the radiance arriving at a
pixel. Draw the floor-to-light path and the floor-to-red-wall-to-light path. Explain what is truncated
by the three-scatter cap and why averaging more independent samples reduces noise without changing
that cap.

**Why sample the light explicitly?** A cosine-weighted random diffuse bounce can miss a small emitter
almost every time. Sample the emitter and trace a bounded shadow ray to test visibility. Explain how
the area PDF becomes a directional PDF and how the preview avoids counting the same diffuse-to-emitter
path twice. Explain why a perfect mirror still counts a direct emitter hit after its deterministic
reflection.

**What is a BVH and when does it help?** A ray that misses a bounds node can skip all triangles below
it. A good hierarchy reduces the number of primitive tests for most rays. Overlap and deep traversal
can erode this advantage. Describe median versus binned SAH, the ray corpus, and the measured build
time, buffer size and throughput. Cite the brute-force agreement check, including edge cases.

**Why Rust and wgpu?** The core expresses host data ownership and safe resource use in Rust. wgpu
allows the same WGSL tracer on native Metal and browser WebGPU. Packing, adapter limits, shader
correctness and platform input paths still require independent tests.

## Explain what a visitor sees

**What does 1 spp while moving mean?** At 800×600 it launches 480,000 primary paths per rendered
frame. Some paths add continuation or visibility rays, so that count is smaller than total ray
queries. Stationary views can reuse prior samples if the scene, lens and sampling state remain valid.
Explain how a light move resets the history and what the ghosting regression test checks.

**What does the runtime do?** It handles input, camera state and one emitter. It writes a small light
update while static geometry and the BVH stay resident. Show how the primary-hit and light-sampling
representations agree after a drag.

**Where would ten times more triangles hurt?** Show the memory and build counters. More geometry
increases buffer and build costs. The ray workload also depends on overlap, visits and shading
coherence. With many emitters, explain light selection and variance, including why sampling one light
avoids a full per-bounce loop over all emitters.

## Defend the evidence

**What did three.js do better?** Read the measured table. Name the scene, actual pixels,
browser/backend, selected settings and metric. Describe where parity was exact, how the raster
baseline approximated the light and which differences were inconclusive. Distinguish frame pacing, GPU
work and image error. [Benchmark protocol](08-stage-7-benchmark-and-comparison.md)

**What does the reference measure?** Explain reference sample count and residual noise, finite depth,
material simplifications and the reference's shared estimator. Describe where a separate physical or
independent rendering reference would test a stronger claim.

**What would you improve first?** Choose from observed evidence. If the bottleneck was throughput,
discuss measured GPU pass costs and traversal. If the issue was visible noise, discuss light sampling,
MIS or denoising and what additional history or inputs would be required. If the bottleneck was load
time, discuss payload or BVH build time.

Prepare one actual bug story with a minimal reproduction, failed assertion, fix and verification. Have
the demo, fallback and benchmark run available. Describe the actual time spent and your own
contributions.
