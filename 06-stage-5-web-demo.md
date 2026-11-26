# Stage 5 · Web demo

**Outcome.** A visitor can open a Cornell Box viewer in desktop Chromium without installing anything.
A static image, short explanation and source link are visible even if WebGPU fails. Allow 2–4 focused
workdays. The [native viewer](05-stage-4-live-gpu-renderer.md) supplies the shared render and
accumulation logic.

## Build and visitor experience

1. Add `wasm32-unknown-unknown` to the pinned toolchain configuration and pin Trunk. Use a thin WASM
   entry point with async initialization and shared shaders. Keep native file I/O, blocking GPU
   readback and native CPU parallelism outside the web build. Record the exact `trunk build --release`
   invocation, target bin and asset paths.
2. Start with one page. Show a Cornell still and a clear action to start the live renderer. Once
   active, expose camera controls, reset, sample count, frame time and internal resolution. Use simple
   presets such as 50%, 75% and 100% scale. Label the current internal dimensions after DPR and preset
   are applied. Keep motion at 1 spp per frame and give idle accumulation a cap. Define and test
   keyboard instructions and focus behavior.
3. Keep the procedural Cornell fixture in the build. Fetch optional scene data only after selection.
   Release the initial page with Cornell even if Sponza remains native-only. A web Sponza variant
   needs a reproducible conversion or asset hash, confirmed rights, loaded triangle count and payload
   measurements. Use the same scene ID for native/web comparisons only when the content and renderer
   settings match.
4. Serve via localhost for tests and HTTPS for hosting. Treat secure context, GPU interface
   availability, adapter/device creation, binding limits, shader/pipeline validation, device loss,
   loading errors and WASM startup as separate failure points. Keep fallback content visible until the
   first successful rendered frame and recover to it after errors. Provide a retry where recovery is
   plausible. A fallback img and explanation should still work without the WASM bundle.
5. Prepare GitHub Pages for the selected public repository and configure Trunk for the actual subpath.
   Test the built site at that path and use the confirmed deployment URL when published. Host
   copyright notices and fallback media with the site.
   [Trunk documentation](https://trunk-rs.github.io/trunk/) ·
   [GitHub Pages project sites](https://docs.github.com/en/pages/getting-started-with-github-pages/what-is-github-pages)

## Validation

- Run release WASM and check desktop Chromium on the M3 plus a second physical machine. Record OS,
  browser version, adapter and whether the result is interactive or fallback. Firefox and Safari are
  exploratory and get individual compatibility notes.
- Test a WebGPU-disabled context, forced device or pipeline failure, broken asset fetch and normal
  resize. Verify that the status and fallback remain readable and that controls work with keyboard
  focus. Test the project subpath with a cold reload.
- Measure first-load transfer bytes, time from start to first rendered frame on a named
  browser/network profile, and the fixed 800×600 Cornell motion run on Chromium. Keep browser frame
  pacing separate from GPU work timing. Record what limits or caps were active. See
  [performance targets](00-introduction.md#performance-targets).

## Acceptance

Show the deployed URL when publication is authorized, the browser/version matrix, a static fallback
capture, payload and timings. A second-device visit should demonstrate either the supported
interactive path or an intentionally tested fallback, with at least one successful run on a second
compatible device before claiming that coverage. Proceed to the
[light playground](07-stage-6-tiny-runtime-light-playground.md).
