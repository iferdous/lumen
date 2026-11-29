# Stage 6 · Interactive light playground

**Outcome.** On native and web, moving a single emitter visibly moves shadows and changes the room's
lighting. The viewer renders a new state every time the light moves and accumulates a cleaner result
when it stops. Allow 2–3 focused workdays.

## Runtime boundary

- Use a dedicated Cornell playground scene ID and one emissive quad with a fixed size, orientation and
  intensity. Keep walls and blocks in a resident static triangle BVH. Store the emitter separately and
  update its small GPU payload on drag. Primary and continuation rays still intersect its geometry.
  Explicit light sampling uses the same position, geometric normal and area, so the emitter and its
  shadow tests stay in sync.
- The viewer owns camera and interaction state. The renderer consumes scene data and exposes a small
  light update. Send an update only when the position changes, and bump the same radiance revision
  that drives camera invalidation. Draw the first new sample with the updated light and reset history
  in that frame. The camera and the light share an invalidation path.
- Pick the visible emitter with a camera ray, then drag on a horizontal plane near the ceiling. Clamp
  it within room bounds with clearance from walls and blocks. Preserve the grab offset and last valid
  position. For a near-parallel ray or lost pointer, end or suspend the operation cleanly. Capture the
  pointer during drag and release on pointer-up/cancel. Disable orbiting during an emitter drag.
- Offer a keyboard-accessible way to reposition the emitter and a reset action. Document control
  bindings. Fixed test positions should visibly change shadows across one block and the indirect tint
  on nearby surfaces after accumulation.

## Validation

1. Unit-test emitter hit and sample agreement after a move, bounds, near-parallel drag, and
   invalidation with unchanged camera. After moving the light, the first submitted render is at 1 spp,
   and a stationary next frame reaches 2 spp.
2. Run a scripted 60-second drag at 800×600 when supported. Record median/p95 frame intervals,
   measured resolution, and update timing. Compare it with an otherwise identical stationary-light run
   at 1 spp per frame. Verify manually that controls stay responsive and that the first updated render
   reflects the latest light state.
3. Save two stills from the same camera at fixed emitter positions and a short clip showing drag,
   moving shadows, and settling. Use an indirect-only diagnostic or a direct-only comparison for the
   bounce-light example if needed to make the difference legible.

## Acceptance

Both supported viewers can move and reset the emitter, the static BVH remains resident, and the tests
and footage show responsive relighting without stale samples. Follow with the
[benchmark comparison](08-stage-7-benchmark-and-comparison.md). A Sponza walkthrough at fixed eye
height or additional lights are optional extensions after the preview evidence is complete.

## Implementation and verification

| Viewer | Open the playground | Move the light | Reset |
|---|---|---|---|
| Native | `gpu-live --scene cornell-playground` or press 3 in the viewer | Drag the ceiling quad or press the arrow keys | L |
| Browser | Open `/lumen/` and choose **Start viewer** | Drag with a mouse or touch, use **Move light**, or hold Shift and press the arrow keys with the image focused | **Reset light** or L |

Dragging elsewhere looks around. The viewer keeps the grab offset and suspends camera movement
during a light drag. Camera and light resets are independent. The original fixed Cornell scene
remains selectable in both viewers and serves the existing camera-path benchmark.

The playground keeps the 34 static triangles in the GPU BVH. An analytic ray intersection and
explicit light sampling read the same emissive quad in the tracing uniform. A changed origin
uses the shared camera and radiance invalidation path. The queue uploads the new parameters,
clears the accumulation and dispatches the new sample in order.
[Area-light shape and sampling](https://www.pbr-book.org/4ed/Shapes/Basic_Shape_Interface) ·
[WebGPU queue and buffer writes](https://www.w3.org/TR/webgpu/#dom-gpuqueue-writebuffer)

- Host tests covered moved hit/sample agreement, occlusion, bounds, grab offset and near-parallel
  input. Metal readback checked the old and new emitter pixels and matched the first updated
  image against a freshly built destination scene at the same seed. With the camera fixed, an
  identical update kept history and a moved light produced successive counts of 1 and 2.
- The native window exercise covered the fitted-film pick, drag, release, first sample, resumed
  accumulation, keyboard movement and reset. Headed Chrome covered pointer capture, suspended
  camera movement, keyboard nudges and both reset controls. Touch drag and cancellation used
  Chrome emulation at 390 × 667. Firefox and WebKit startup both reached WebGPU.

### Fixed-camera images

Both frames are 800 × 600 at 120 samples per pixel. Watch the tall block's shadow move from the
green wall toward the floor behind it. The ceiling and back wall also pick up a different tint
from bounced light. The 12.5-second native recording includes 60 moving frames at 1 spp, an
immediate held frame at 2 spp and a final frame at 121 spp.

| Light toward the red wall | Light toward the green wall |
|---|---|
| ![Cornell Box with the ceiling light to the left](benchmarks/results/cornell-light-left.png) | ![Cornell Box with the ceiling light to the right](benchmarks/results/cornell-light-right.png) |

The recording, numbered source frames, full timing traces and browser screenshots are on SSK
under `out/stage-6/`.

## Measurement

The Apple M3 ran a fixed camera at 800 × 600 internal and output pixels, three bounces and one
sample per pixel per submitted frame. Each condition warmed up for 10 seconds and ran for 60
seconds. Both conditions used the same playground shader and per-frame history reset.

| Viewer | Light | Frames | Median interval | p95 interval |
|---|---|---:|---:|---:|
| Native Metal | Scripted drag | 3,598 | 16.67 ms | 16.84 ms |
| Native Metal | Stationary | 3,602 | 16.65 ms | 19.42 ms |
| Chrome WebGPU | Scripted drag | 3,600 | 16.70 ms | 17.50 ms |
| Chrome WebGPU | Stationary | 3,600 | 16.70 ms | 17.40 ms |

Native intervals are between presentation calls returning. Browser intervals are between frame
submissions in `requestAnimationFrame`. The native median GPU compute pass was about 7.82 ms
in both conditions. Native host staging for the scripted light had a 0.46 μs median and a
0.75 μs p95. These timings cover the host update through invalidation. The browser host samples
fell below its timer resolution at the median and p95. The four runs show similar frame pacing
on this machine. [Run manifest and verification](benchmarks/results/stage-6-m3.json)

### Reproduce

Use the [README build and cache setup](README.md#run-the-webgpu-demo). Run visible timing
conditions sequentially, with other GPU workloads stopped.

```sh
cargo build --locked --release --features live --bin gpu-live
cargo test --locked --features live --lib runtime_light_updates -- --ignored --nocapture
target/release/gpu-live --scene cornell-playground --width 400 --height 300 --verify-window out/stage-6/native-window.json
target/release/gpu-live --scene cornell-playground --light-benchmark drag --benchmark out/stage-6/native-drag.json
target/release/gpu-live --scene cornell-playground --light-benchmark stationary --benchmark out/stage-6/native-stationary.json
target/release/gpu-live --scene cornell-playground --record out/stage-6/native-capture
python3 benchmarks/stage4_clip.py out/stage-6/native-capture out/stage-6/cornell-light-drag.mp4
```

The clip encoder uses Pillow and FFmpeg. Pass `--ffmpeg PATH` to use a bundled executable.

For the browser, use the Playwright setup in the [Stage 5 reproduction notes](06-stage-5-web-demo.md#reproduce).

```sh
node benchmarks/stage5.mjs light-checks http://127.0.0.1:8766/lumen/ out/stage-6/browser-checks
LUMEN_TRIALS=1 node benchmarks/stage5.mjs light-drag http://127.0.0.1:8766/lumen/ out/stage-6/web-drag
LUMEN_TRIALS=1 node benchmarks/stage5.mjs light-stationary http://127.0.0.1:8766/lumen/ out/stage-6/web-stationary
```
