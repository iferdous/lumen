# Lumen v0.1.0-preview.1

Lumen renders stills on a native GPU and runs an interactive Cornell Box in desktop Chrome. The preview includes an original [product lighting study](studio-lighting.md), where moving a softbox changes dial relief and cast-shadow placement. The [asset manifest](../assets/README.md) identifies the original assets, third-party inputs and bundled notices.

The source and prerelease are public. Try the Cornell Box over HTTPS or download the site bundle and raw evidence from the release. The portfolio summary and résumé copy are below. [Live demo](https://iferdous.github.io/lumen/) · [Preview release](https://github.com/iferdous/lumen/releases/tag/v0.1.0-preview.1)

## Roadmap closeout

The preview roadmap runs from Stage 0 through Stage 8. Each stage's implementation and evidence are in the build-order table. The remaining acceptance check is hardware WebGPU on a second physical Chromium computer. The procedure can produce a headless device record against the hosted release. [Stage list](../README.md#build-order) · [Second-device procedure](../06-stage-5-web-demo.md#check-a-second-physical-computer)

## Supported configurations

| Configuration | Evidence |
|---|---|
| CPU on macOS, Ubuntu and Windows | Locked test and lint jobs in GitHub Actions |
| Native GPU on Apple Silicon | Apple M3 Metal readback and shader probes, clean native builds, offscreen still and live checks |
| Native GPU on Windows or Linux | Host builds, tests and lints in CI. Physical GPU execution remains unverified. |
| Desktop Chromium with hardware WebGPU | Chrome 158.0.8127.88 on the Apple M3. A second physical device is pending. |
| Narrow and touch browser layouts | 390 px viewport, touch input and keyboard workflows verified using Chrome automation on the Mac |
| Browsers with WebGPU unavailable or JavaScript disabled | Static Cornell image. The viewer keeps it visible on errors and retries. |
| Exploratory Firefox and WebKit | Playwright Firefox reached the still after a WebGPU surface error. Playwright WebKit 27.2 reached the live viewer. Desktop Firefox and Safari remain outside the tested support matrix. |

## Verification record

Native and web code were built from a clean Git export of `d6f2778250cf503ebfff1c1d2eea2cfb656c9496`. On the Apple M3, all five hardware tests passed, including the gradient sentinel, packed records, closest-hit probes, bounded visibility, display encoding and accumulation resets. The short Cornell and Sponza native viewer smoke runs used offscreen Metal. [Checks and file hashes](../benchmarks/results/stage-8/validation.json)

Chrome's adapter reported Metal 3 and a hardware Apple M3, with the fallback-adapter flag false. Desktop and touch workflows passed headlessly from the clean local bundle. After blocking external requests, the still and live viewer both loaded from the project path. The credits link was served from that path. The local candidate's renderer JavaScript and WASM are byte-for-byte identical to the Stage 7 Mac bundle. The separately compiled GitHub build has its own hashes. [Web workflow](https://github.com/iferdous/lumen/actions/runs/46303501442) · [Native workflow](https://github.com/iferdous/lumen/actions/runs/46303501406)

The public Pages build deployed from `a2f996ba2713d6b446170e672919d783487ab736`. Fresh, signed-out headless Chrome contexts passed the hosted viewer and light-playground suites on the Apple M3. The hosted bundle was checked against the workflow artifact. [Public deployment](https://github.com/iferdous/lumen/actions/runs/46305545037)

## Reproduce the build

Use Rust 1.95.0 via `rust-toolchain.toml`, Python 3 and the [pinned Trunk tools](../scripts/install_web_tools.sh). Run from the repository root. The [SSK cache setup](../README.md#run-the-cpu-reference) keeps toolchain state and build output on the project drive. Get the Rust toolchain and locked dependencies on a fresh installation before using `--offline`.

```sh
cargo build --locked --release --features live --bin gpu-offline --bin gpu-live
target/release/gpu-offline --sentinel
target/release/gpu-offline --scene cornell --width 400 --height 300 --spp 64

bash scripts/install_web_tools.sh
export PATH="$PWD/.cache/bin:$PATH"
trunk build --release --locked --public-url /lumen/ --dist out/preview/serve/lumen
python3 scripts/check_web_bundle.py out/preview/serve/lumen /lumen/
python3 -m http.server 8766 --bind 127.0.0.1 --directory out/preview/serve
```

Open the [local demo](http://127.0.0.1:8766/lumen/), activate **Start viewer**, and move the light by dragging it or using Shift + the arrow keys with the canvas focused. The static bundle can be unzipped into an equivalent `lumen/` server directory. On deployment use HTTPS. The Cornell scene is embedded and needs no scene download. Run `python3 scripts/fetch_sponza.py` to fetch the separate native benchmark asset.

### Native and convergence checks

```sh
cargo fmt --all --check
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --features live --all-targets
cargo clippy --locked --features live --all-targets -- -D warnings
cargo test --locked --features live --lib gpu -- --ignored --nocapture
python3 benchmarks/stage8.py
```

The analysis script requires NumPy. It measures linear output at 4, 16 and 64 spp across six seeds, against a reference averaged from two independent 1,024-spp renders of the same 80 × 60 Cornell camera. Its gate uses the ratio of median normalized RMSE at 64 and 4 spp, allowing up to 0.65. Closest-hit probes include hits and misses and the visibility probes use bounded rays. Live checks exercise accumulation resets on changes to camera, film and light. [Lighting and convergence data](../benchmarks/results/stage-8/lighting-and-convergence.json)

The measured medians were 0.2649 at 4 spp, 0.1285 at 16 spp and 0.0592 at 64 spp. The 64-spp error was 22.3% of the 4-spp error, within the prespecified limit.

### Browser checks

```sh
cargo clippy --locked --features web --target wasm32-unknown-unknown --bin lumen-web -- -D warnings
npm ci --prefix benchmarks/browser
export LUMEN_PLAYWRIGHT="$PWD/benchmarks/browser/node_modules/playwright-core/index.mjs"
export LUMEN_HEADLESS=1
node benchmarks/stage5.mjs checks http://127.0.0.1:8766/lumen/ out/preview/browser
node benchmarks/stage5.mjs light-checks http://127.0.0.1:8766/lumen/ out/preview/browser
```

These checks exercise the start and stop controls, warm-up and refinement, keyboard focus, drag, scale, resize and touch. Injected browser and transport failures cover context, WebGPU, adapter, device, limits, pipeline and missing WASM. Destroying the real GPU device verifies that the still returns and a retry recreates the renderer. [Browser acceptance procedure](../06-stage-5-web-demo.md#reproduce)

## Measured limits

- The Stage 7 browser comparison measured a 16.70 ms median submission interval for both Lumen WebGPU and three.js r180 WebGL2 at 800 × 600 on the Apple M3. Image error varied by region and sample budget. [Matched comparison](../benchmarks/results/stage-7/comparison.md)
- Full Sponza reached about 5.1 offscreen submissions per second at 800 × 600 and 2.7 at 1280 × 720 on that M3. Both were below the 30 FPS planning target. The earlier 1080p, 100-spp offline Sponza run also exceeded its 10-second target. Keep offscreen submission, displayed frame pacing and offline completion times distinct. [Native timing evidence](../benchmarks/results/stage-7/comparison.md) · [Offline timing evidence](../README.md#stage-3-metal-benchmark)
- The renderer supports opaque Lambertian surfaces, perfect mirrors and emitters. Sponza uses the `Kd` RGB values as diffuse albedo and omits texture, normal, alpha and specular maps. The studio dial is a fixed-camera offline preset. Production product photography needs a richer material and asset pipeline. [Research and use-case boundaries](studio-lighting.md)

## Portfolio and résumé copy

**Portfolio summary.** Built a Rust and WGSL path tracer with a CPU reference, software BVH, native Metal viewer and interactive browser Cornell Box. Verified the GPU buffers and intersections against CPU results, and measured a matched three.js comparison. Added an original audio-dial lighting study that demonstrates how re-positioning a softbox changes product contrast and cast shadows.

- Built and benchmarked a Rust/WGSL path tracer. Achieved 16.70 ms median submitted-frame intervals in Chrome WebGPU at 800 × 600 on an Apple M3 on a fixed Cornell path with 1 spp during motion. [Comparative benchmark](../benchmarks/results/stage-7/comparison.md)
- Implemented a flattened SAH BVH and checked closest-hit and bounded visibility results against brute force over 3,045 validation rays. Measured roughly 1,134× combined query throughput on full Sponza in a single-threaded release benchmark, with build and packing time excluded. [CPU BVH evidence](../README.md#stage-2-bvh-and-sponza)
- Implemented a keyboard- and touch-operable WebGPU light playground with progressive refinement, a static fallback and tested device-loss recovery. [Light playground evidence](../07-stage-6-tiny-runtime-light-playground.md#implementation-and-verification)

See the [interview appendix](../10-appendix-interview-prep.md) for the underlying engineering choices.
