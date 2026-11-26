# Optional one-day Lumen spike

Use this to see whether tracing and debugging light transport is work you want to continue. The output
is one CPU still, several small tests and a clear decision about the next session. Allow one focused
day. For context see the [project direction](00-introduction.md) and
[CPU debugging guide](use-cases.md#cpu-renderer).

## Morning · Geometry

1. Create a small throwaway Rust binary and record the compiler version. Use the math and camera
   conventions in [Stage 1](02-stage-1-math-and-cpu-path-tracer.md).
2. Implement vector arithmetic, a camera ray, and two-sided Möller–Trumbore intersection. Use tests
   with hand-computable `t`, barycentric coordinates, a parallel ray and a miss. Build the Cornell
   room, two blocks and a generous ceiling emitter out of quads.
3. Render a first-hit normal or primitive-ID PPM. Confirm the camera and two triangles per quad before
   adding lighting. [Ray Tracing in One Weekend](https://raytracing.github.io/)

## Afternoon · Transport and image

1. Start with cosine-weighted Lambertian bounces, the black background and the emissive quad. Keep an
   explicit 3-scatter cap and a deterministic seed. Write a 400×300 PPM at 16 spp, with Reinhard and
   sRGB. If it is slow, debug at lower resolution before restarting the full shot.
2. Compare direct-only and three-scatter renders. The first draft may be noisy with a BSDF-only
   estimator, especially if the emitter is small. Increase its area or try a higher-spp crop before
   treating weak bleeding as an implementation failure. Keep the same fixture and settings for
   comparisons.
3. Follow one pixel through the path and check the ceiling winding and emitted contribution. If
   small-emitter noise remains the main issue, annotate it for the explicit sampler in Stage 1.

## Decision and evidence

Save the scene, tests, normals view, still and one short note with settings, timing, the main
difficulty and what you would try next. Continue to [Stage 0](01-stage-0-environment-and-scaffold.md)
if the geometry is verified, the image shows plausible transport at the tested sample count, and you
can explain the next debugging step. If the image is inconclusive and there is a specific diagnosis to
test, record it and decide whether a second targeted session is worth it. Use the experience and the
evidence together when deciding whether to invest in the full project.
