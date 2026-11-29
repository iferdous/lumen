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

## Implementation and verification

The Stage 5 browser release uses Rust 1.95.0, wgpu 30.0.2, wasm-bindgen 0.2.130, Binaryen 133 and
Trunk 0.22.2. It serves one procedural Cornell scene. The on-screen controls expose the
actual internal pixels after device pixel ratio and render scale. At 100%, the film is capped
at 800×600. The default is 75% and the idle cap is 128 spp.

The Chrome suite checks the static page without JavaScript, the secure-context and WebGPU
preflights, no adapter, failed device creation, rejected binding limits, invalid WGSL,
a failed WASM fetch and loss of a live GPU device. Both the failed fetch and device loss
recover through the visible Retry button. The live controls were exercised with pointer and
keyboard events, including inactive canvas focus, resized layout and a cold subpath reload.

| Browser on the Apple M3 | Coverage |
|---|---|
| Google Chrome 158.0.8127.88 | Release WASM, interactive controls, fallback and recovery, fixed-resolution benchmark |
| Playwright Firefox 159.0 | Exploratory startup reached live WebGPU |
| Playwright WebKit 27.2 | Exploratory startup reached live WebGPU |
| Safari 26.6.2 | WebDriver requires the host's Allow Remote Automation setting. Safari remains unverified |

The separate physical-device check remains open.
[Browser verification evidence](benchmarks/results/stage-5-browser-checks.json) ·
[Static fallback capture](benchmarks/results/lumen-web-fallback.png)

All three fixed Chrome runs exceeded the 30 FPS median target on the tested M3.
The median interval was 16.70 ms, and the individual p95s were 33.60, 17.80 and 33.40 ms.
All submitted frames used exactly 1 spp. The WASM body is 249,563 bytes. Same-origin
HTTP transfer across page resources was 195,803 bytes before Start and 512,561 bytes
through the first frame. A separate 1.5 KB favicon removed a duplicate cold fetch of
the 171 KB still. [Machine and run manifest](benchmarks/results/stage-5-m3.json) ·
[Browser benchmark summary](README.md#stage-5-browser-benchmark)

### Check a second physical computer

On the second desktop or laptop, open the [live demo](https://iferdous.github.io/lumen/) in Chrome.
Confirm that the still loads, select **Start viewer**, and wait for the sample count to rise.
Drag the light or use **Move light** to confirm that the shadows respond. Record the OS, Chrome
version, adapter from **Render settings**, and the outcome. If the viewer falls back, record the
visible message and confirm that the still can still be viewed.

For a headless record from a checkout with Node.js and Google Chrome installed, run the following
from the repository root. In PowerShell, set `$env:LUMEN_HEADLESS = '1'` before running the `node`
command without its `LUMEN_HEADLESS=1` prefix.

```sh
npm install --cache .cache/npm --prefix .cache/node --save-exact playwright-core@1.65.1
LUMEN_HEADLESS=1 node benchmarks/stage5.mjs device-check https://iferdous.github.io/lumen/ out/stage-8/second-device
```

The JSON and screenshot record the result, including the adapter actually requested by the viewer.
An interactive result with a hardware adapter on the second physical machine closes the compatibility
check. A fallback result documents that machine's behaviour and leaves hardware coverage pending.

### Reproduce

Use the [README build commands](README.md#run-the-webgpu-demo). The exact project bundle uses
`--public-url /lumen/`, targets `lumen-web` through `web/index.html`, and serves the built
directory under `/lumen/`. The release contains the fallback PNG, CSS, entry JS, generated
bindings and WASM. The start action loads the last two files on demand. Use `?scene=cornell`
for the fixed emitter on a Stage 6 build. The `bench` mode selects the fixed scene itself.

```sh
python3 scripts/check_web_bundle.py out/stage-6/serve/lumen /lumen/
export TMPDIR="$PWD/.cache/tmp" npm_config_cache="$PWD/.cache/npm"
npm install --prefix .cache/node --save-exact playwright-core@1.65.1
node benchmarks/stage5.mjs checks 'http://127.0.0.1:8766/lumen/?scene=cornell' out/stage-5/checks
node benchmarks/stage5.mjs bench http://127.0.0.1:8766/lumen/ out/stage-5/measured
```

The benchmark uses the visible Chrome window and fresh browser contexts with the HTTP cache
disabled. It measures transfer over unthrottled localhost and records click-to-first-completed
GPU frame. Each fixed run uses a 10-second warm-up and 60 seconds of the native Cornell camera
path with the three-bounce, 1-spp workload.

### Publication

The public viewer is served over HTTPS at `/lumen/`. The [web workflow](.github/workflows/web.yml)
builds the bundle on push and deploys from the default branch when dispatched with `publish=true`.
Headless Chrome checks on Apple M3 covered the hosted viewer and its static fallback. A second
physical Chromium device is pending. [Live demo](https://iferdous.github.io/lumen/) ·
[Deployment run](https://github.com/iferdous/lumen/actions/runs/46305545037)
