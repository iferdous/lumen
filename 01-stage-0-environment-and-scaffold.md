# Stage 0 · Environment and scaffold

**Outcome.** A small Rust repo builds and tests on the M3 Mac, with a locked dependency set, clear
platform boundaries, and an asset plan. Allow 1–2 focused workdays. Start from the
[project direction](00-introduction.md). If the [spike](spike-cornell-box-cpu.md) was run, carry over
code and tests once their conventions match Stage 1.

## Repository and build

1. Record the exact SoC and GPU core count if available, unified memory, macOS build, architecture,
   and tool versions. Confirm a native ARM64 build for benchmarks. Record OS, power conditions and
   display refresh later with each run.
2. Pin a stable Rust version in `rust-toolchain.toml`. Commit `Cargo.lock`. Select mutually compatible
   wgpu, winit and Rust versions with the official docs and a minimal build check, including shader
   creation when Stage 3 starts. Record the resolved versions and chosen feature flags. Pin Trunk when
   the WASM build is introduced.
3. Use a library with thin `cpu`, `gpu-offline`, and `live` binaries, plus a thin WASM entry point.
   Keep CPU-only as the default. Gate native windowing, blocking readback and Rayon by target or
   feature. Keep renderer initialization async so the same core can initialize on the browser. Use
   `clap` for native CLI and `image` with only the necessary encoders. Keep the dependency list
   limited to implemented features.
4. Prefer this layout as modules are introduced. Track small authored fixtures, camera paths, credits
   and fallback images. Ignore downloads, build outputs and generated runs by directory.

```text
src/                renderer library, CPU and GPU modules
src/bin/            native binaries and WASM viewer entry point
shaders/            WGSL compute and display passes
tests/fixtures/     small authored or generated fixtures
benchmarks/paths/   versioned camera tracks and pose lists
benchmarks/results/ results and manifests selected for publication
web/                Trunk source HTML and public assets
docs/               architecture, decisions and asset credits
assets/raw/         local downloads, ignored
out/                generated local renders and captures, ignored
```

5. Set up `cargo fmt --all -- --check`, `cargo test --locked` and
   `cargo clippy --locked --all-targets -- -D warnings` for the supported CPU configuration. Add
   native GPU compile checks and the WASM build as those targets land. Keep tests that require a real
   adapter or browser labelled and document how to run them. If the remote repo is set up, run CPU CI
   on macOS, Linux, and Windows. Record actual statuses, including CI pending if there is no remote
   yet.

## Assets and smoke tests

- The Cornell fixture will be authored in code and is the zero-download smoke test. Record that its
  geometry and lighting are original and cite Cornell's work.
- For Sponza, record the McGuire archive source, credit and licence. Download during early setup or
  Stage 2, then record the exact file, SHA-256, selected OBJ and MTL, import transform, and loaded
  count once the importer exists. Keep renderer and CI smoke tests runnable from a clean checkout
  without it.
- Use a deterministic generated dense scene as the repeatable BVH fixture. Add Stanford scans or
  Bistro only to answer a specific follow-up question. See [asset research](docs/research.md#scenes).
- Set up the repo README with build commands and a planning status. Create `docs/architecture.md` with
  the shared scene model and backend boundaries.

## Acceptance

Record the local format, test and lint output, the pinned versions and dependency boundaries, a
clean-checkout smoke command, asset provenance plans, and live CI status if available. With those in
place, proceed to [Stage 1](02-stage-1-math-and-cpu-path-tracer.md).
