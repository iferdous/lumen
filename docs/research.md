# Lumen research and provenance

Initial sources checked November 25, 2026. GPU renderer and native window sources checked
November 27, 2026. Stage 5 browser and publishing references checked November 27, 2026.

## Related projects

- **tchauffi/rust-raytracer** documents CPU, GPU offline and interactive GPU entry points and a
  browser demo. GitHub currently resolves the older `rust-rasterizer` URL to `rust-raytracer`. Use it
  as a scope and code-organization reference. The README's timings describe that project.
  [Repository](https://github.com/tchauffi/rust-raytracer)
- **Siroko/kansei** publishes a creative-coding engine and shares WGSL between Rust and TypeScript
  variants. Its gallery is a useful reference if Lumen eventually merits multiple examples.
  [Repository](https://github.com/Siroko/kansei) · [Gallery](https://kansei.graphics/)
- **meshy-dev/ThreeRT** provides an example of publishing paired render comparisons and describing
  settings. Its authors report 15.5 ms for ThreeRT in Bistro night at 1280×720 on an Apple M3 Max.
  Their implementation uses hardware ray queries where supported. The result describes their renderer
  and machine. [ThreeRT README](https://github.com/meshy-dev/ThreeRT#against-threejs-at-full-power) ·
  [Comparison methodology](https://github.com/meshy-dev/ThreeRT/blob/main/docs/COMPARE.md)

## Scenes

| Scene | Project role | Source, provenance and terms |
|---|---|---|
| Cornell Box | Original procedural fixture and public demo | Cornell's physical experiment measured geometry, lighting and reflectance. Credit Cindy Goral, Kenneth Torrance, Donald Greenberg, and Bennett Battaile for the 1984 work. Lumen supplies its own variant geometry, parameters and rendered media. Use this fixture for qualitative and numerical regression checks within Lumen's scene model. [Cornell University](https://bowers.cornell.edu/cornell-box) |
| Crytek Sponza, McGuire OBJ | Primary scale workload | McGuire's archive lists 262,267 source triangles, 184,330 vertices and CC BY 3.0, with credit to Frank Meinl and Crytek. The archive documents changes and a separate banner object. The pinned OBJ contains 153,635 position records and produces 262,267 triangles before validation. Lumen drops one collinear triangle. The [asset manifest](../assets/crytek-sponza.json) records the exact files and the rejected face. Credit the model and archive, link the licence, and describe Lumen's changes. [Archive](https://casual-effects.com/g3d/data10/index.html) · [Asset metadata](https://casual-effects.com/g3d/data10/common/model/crytek_sponza/info.js) · [Archive download](https://casual-effects.com/g3d/data10/common/model/crytek_sponza/sponza.zip) · [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/) |
| Khronos Sponza glTF | Separately licensed alternative to evaluate if needed | The model and associated files are listed under the CRYENGINE Limited License Agreement. The CC BY 4.0 grant applies to metadata. Use the primary OBJ for the planned workload and check terms and content before any substitution. [Khronos licence](https://github.com/KhronosGroup/glTF-Sample-Assets/blob/main/Models/Sponza/LICENSE.md) |
| Amazon Lumberyard Bistro | Optional larger workload | NVIDIA ORCA states CC BY 4.0 and lists 2,832,120 exterior triangles and 1,046,609 interior triangles. Its FBX/Falcor source requires additional conversion. Keep any tested variant and derived assets identifiable. [NVIDIA ORCA](https://developer.nvidia.com/orca/amazon-lumberyard-bistro) |
| Stanford Bunny and Dragon | Optional local research fixtures | Stanford permits free redistribution of the data with acknowledgement and describes research use, publication of images and limits on commercial use. Its zippered Bunny reconstruction lists 69,451 triangles. Dragon counts depend on the chosen resolution. Verify the exact package and applicable terms before using either model or its rendered images publicly. Use a generated dense mesh for the shipped fixture. [Stanford 3D Scanning Repository](https://graphics.stanford.edu/data/3Dscanrep/#bunny) |

For imports, record the archive hash, internal filename, conversion tool and version, transform,
winding, material and texture choices, loaded counts, dropped faces, and whether redistribution is
planned. Source counts and loaded counts can differ because of triangulation, filtering and optional
submeshes. Publish notices with the deployed assets and processed variants.

## Rendering algorithms

- **Ray and camera basics.** Work through the ray, camera, material and BVH chapters as needed. Write
  the Rust implementation and tests around Lumen's conventions.
  [Ray Tracing in One Weekend series](https://raytracing.github.io/)
- **Triangle test.** Möller–Trumbore solves for the ray distance and two barycentric coordinates
  without precomputing a plane equation. Numerical handling of shared edges requires care.
  [Möller and Trumbore, 1997](https://doi.org/10.1080/10867651.1997.10487468) ·
  [Author's publication list](https://fileadmin.cs.lth.se/cs/Personal/Tomas_Akenine-Moller/publications.html)
- **BVH and SAH.** For a binary split, the SAH estimate is
  `C_trav + C_isect × (A_left/A_parent × N_left + A_right/A_parent × N_right)`. It estimates expected
  cost using relative surface area and primitive counts. Measure real traversal and construction
  because overlap, ray distribution and builder choices affect performance.
  [PBRT BVH chapter](https://pbr-book.org/4ed/Primitives_and_Intersection_Acceleration/Bounding_Volume_Hierarchies)
  ·
  [Aila, Karras and Laine](https://research.nvidia.com/publication/2013-09_quality-metrics-bounding-volume-hierarchies)
- **Transport.** A BSDF-only mode is useful for a constrained reference check. Explicit light sampling
  reduces variance for small emitters. PBRT's simple integrator shows how a light-sampling estimator
  handles directly sampled emitters and specular arrivals. The next chapter adds MIS and Russian
  roulette.
  [PBRT simple path tracer](https://pbr-book.org/4ed/Light_Transport_I_Surface_Reflection/A_Simple_Path_Tracer)
  ·
  [PBRT improved path tracer](https://pbr-book.org/4ed/Light_Transport_I_Surface_Reflection/A_Better_Path_Tracer)
- **Colour.** The plan uses a reproducible Reinhard curve and exact sRGB transfer. Calculate image
  metrics in their declared domains. Test CIEDE2000 against independent pairs before using it in a
  comparison. [W3C colour conversion](https://www.w3.org/TR/css-color-4/#color-conversion-code) ·
  [Sharma, Wu and Dalal test data](https://hajim.rochester.edu/ece/sites/gsharma/ciede2000/)

## Stack and build references

- **GPU compute.** wgpu is the host API, WGSL the shared shader language. Use the actual device
  capabilities and the specification's layout and limit rules. WebGPU is exposed in secure contexts
  and still requires an available adapter and suitable limits. The browser support claim comes from
  the tested platform matrix at release. [wgpu](https://wgpu.rs/) ·
  [WGSL layout](https://www.w3.org/TR/WGSL/#alignment-and-size) ·
  [WebGPU specification](https://www.w3.org/TR/webgpu/)
- **Web build.** Trunk builds the Rust WASM and loader. GitHub Pages can host a static project site
  from a public repository on GitHub Free. Verify the project's actual base path and access.
  [Trunk](https://trunk-rs.github.io/trunk/) ·
  [GitHub Pages](https://docs.github.com/en/pages/getting-started-with-github-pages/what-is-github-pages)
- **Comparison.** Pin three.js and document actual backend and shadow configuration. Its WebGPU
  renderer can fall back to WebGL 2. Its rectangle area light has no shadow support, so the comparison
  must describe how Cornell's area emitter is approximated.
  [WebGPURenderer](https://threejs.org/docs/pages/WebGPURenderer.html) ·
  [RectAreaLight](https://threejs.org/docs/pages/RectAreaLight.html)

## Stage 3 · GPU decisions and validation

| Question | Source and project decision |
|---|---|
| How should native GPU support be enabled? | wgpu 30.0.2 declares Rust 1.87 as its minimum. Lumen pins 30.0.2 under the optional `gpu` feature and builds with the project's Rust 1.95.0. It requests core WebGPU device limits and logs those separately from the adapter maxima. GPU timestamp queries are enabled only when exposed by the adapter. [wgpu crate release](https://docs.rs/crate/wgpu/30.0.2) · [wgpu 30.0.2 limits](https://docs.rs/wgpu/30.0.2/wgpu/struct.Limits.html) |
| Can Rust upload the existing records directly? | In WGSL, `vec3<f32>` aligns to 16 bytes and occupies 12, so a following scalar can occupy byte 12. Lumen checks host alignment and the stride of whole records as well as individual offsets. Uniform members also get explicit offsets. A GPU probe reads the second and later records and samples the emitter fields to catch discrepancies that host-only tests can miss. [WGSL alignment and size](https://www.w3.org/TR/WGSL/#alignment-and-size) · [Address-space layout constraints](https://www.w3.org/TR/WGSL/#address-space-layout-constraints) |
| When is a rendered image safe to read? | Queue order and pass resource rules govern access to storage and copies. Lumen groups several bounded compute passes into a submission, copies accumulation to a dedicated `MAP_READ | COPY_DST` buffer, and polls the final submission before reading the mapped range. The display pass reads the same accumulation after compute. [WebGPU synchronization](https://www.w3.org/TR/webgpu/#synchronization) · [wgpu device polling](https://docs.rs/wgpu/30.0.2/wgpu/struct.Device.html#method.poll) |
| What makes the two tracers comparable? | Use exact integer PCG vectors and the same sample indices at each pixel. WGSL permits variation in floating-point results, so check analytic cases first and compare matched linear images against the variation between independent CPU renders. Record differences around primary geometry edges separately. That mask cannot identify changes to secondary hits or light visibility. For transport, the PBRT simple estimator is the closest reference for explicitly sampled emitters. Lumen's pure NEE and BSDF modes follow its existing Stage 1 conventions. [GPU hash paper](https://jcgt.org/published/0009/03/02/) · [WGSL floating-point accuracy](https://www.w3.org/TR/WGSL/#floating-point-accuracy) · [PBRT simple path tracer](https://pbr-book.org/4ed/Light_Transport_I_Surface_Reflection/A_Simple_Path_Tracer) |
| Which threadgroup size should be used? | Apple recommends choosing group dimensions with the pipeline's execution width and per-group maximum in mind. Aila and Laine demonstrate that divergence and work distribution can strongly affect traversal throughput in their GPU experiments. Their results motivate tests on Lumen's actual rays and GPU. Lumen compares 64 and 256 invocations on the same Sponza image and separates the first-to-last GPU pass interval from mapped wall time. Hardware counters would be needed to distinguish occupancy, memory stalls and other causes. [Apple threadgroup guidance](https://developer.apple.com/documentation/metal/calculating-threadgroup-and-grid-sizes) · [Aila and Laine, 2009](https://research.nvidia.com/publication/2009-08_understanding-efficiency-ray-traversal-gpus) |
| Where does display encoding happen? | Path throughput and the running sum are linear. The fullscreen pass divides by the count and applies Reinhard for beauty and direct lighting. With an sRGB attachment the pass returns linear display values. For a plain 8-bit surface expecting sRGB values, it applies the piecewise transfer formula in WGSL. A hardware readback test compares both attachment types against the CPU PNG. [WebGPU texture formats](https://www.w3.org/TR/webgpu/#texture-formats) · [W3C sRGB transfer](https://www.w3.org/TR/css-color-4/#color-conversion-code) |

## Stage 4 · Native presentation and motion

| Question | Source and project decision |
|---|---|
| Which window lifecycle owns the surface? | winit 0.30.13's `ApplicationHandler` creates the window on `resumed` and draws on `RedrawRequested`. The wgpu instance receives the event loop's display handle, and the adapter request receives the real surface. On macOS, the pin includes fixes for macOS 26 and IME handling. [winit application lifecycle](https://docs.rs/winit/latest/winit/application/trait.ApplicationHandler.html) · [winit release notes](https://docs.rs/winit/0.30.13/winit/changelog/v0_30/) |
| How is a drawable interruption recovered? | wgpu 30 separates timeout, occlusion, outdated, lost and validation states. The viewer backs off transient acquisition, reconfigures outdated surfaces, and recreates a lost surface on the current device. It applies deferred configuration after an acquired suboptimal frame has been presented. Zero physical size suspends drawing. The device-lost callback provides the exit reason for unrecoverable failures. [wgpu acquisition result](https://docs.rs/wgpu/latest/wgpu/enum.CurrentSurfaceTexture.html) · [surface configuration](https://docs.rs/wgpu/latest/wgpu/struct.Surface.html#method.configure) |
| What changes the film? | Window size is measured in physical pixels. A Retina window can have twice as many surface pixels per axis as its logical extent. Projection uses the internal film extent, and the display pass fits the film to a centered viewport. On-screen resize and a monitor scale change can therefore keep accumulation. Replacing the film changes dispatch geometry, the buffer and the projection together. [winit physical size](https://docs.rs/winit/0.30.13/winit/window/struct.Window.html#method.inner_size) · [Apple CAMetalLayer drawable size](https://developer.apple.com/documentation/quartzcore/cametallayer/drawablesize) |
| How does a new pose avoid stale radiance? | A reset and its first one-sample compute pass go into the same submission. wgpu schedules `write_buffer` transfers before that submission's commands, so the camera uniform and reset take effect before the first traced sample. Retained buffers survive camera motion. Exposure updates only the display uniform. The base seed advances by one for each submitted history generation to keep first samples varied during movement. [wgpu queue writes](https://docs.rs/wgpu/latest/wgpu/struct.Queue.html#method.write_buffer) · [WebGPU queue timeline](https://www.w3.org/TR/webgpu/#programming-model-timelines) |
| What does the frame timing measure? | Native benchmarks request `Immediate`, then consider `Mailbox` or `Fifo` according to reported capabilities. On Metal, drawable acquisition may wait for the Core Animation drawable pool. Host times use consecutive returns from `Queue::present`. GPU timestamps cover only the compute pass, using a two-slot asynchronous readback ring. A nominal refresh rate and a present mode alone cannot establish when a frame reached scanout. [wgpu present modes](https://docs.rs/wgpu/latest/wgpu/enum.PresentMode.html) · [Apple drawable lifetime](https://developer.apple.com/library/archive/documentation/3DDrawing/Conceptual/MTLBestPracticesGuide/Drawables.html) · [Apple CPU/GPU synchronization](https://developer.apple.com/documentation/metal/synchronizing-cpu-and-gpu-work) |

An early 1280×720 Sponza trial timed out while waiting for its final Metal work. A process sample
showed driver queue destruction waiting in `MTLCommandBuffer.waitUntilCompleted`. Lumen limited
pending submissions to two and moved the drain into the running event loop. Work-done callbacks
run after earlier map callbacks, which lets the app collect completed timestamps at shutdown.
wgpu also documents a separate Metal drawable acquisition problem when a window becomes
occluded. These observations motivated explicit bounds and separate logging for visibility and
GPU progress. [wgpu work-done callback](https://docs.rs/wgpu/latest/wgpu/struct.Queue.html#method.on_submitted_work_done) · [wgpu occlusion issue](https://github.com/gfx-rs/wgpu/issues/8309)

For Sponza shader profiling, capture a fixed three-bounce frame from each internal extent and
compare compute time against the display pass. Use separately labelled zero- and one-bounce
diagnostics at the same pose to bound the effect of continuation and shadow work before changing
BVH structure. Apple's Metal tools expose occupancy, memory bandwidth, limiter counters and
per-line shader cost. Those counters can distinguish hypotheses that compute timestamps alone
leave unresolved. [Apple Metal profiling workflow](https://developer.apple.com/documentation/Xcode/Metal-developer-workflows) · [Apple GPU optimization](https://developer.apple.com/documentation/Xcode/Optimizing-GPU-performance)

## Stage 5 · WebGPU, delivery and measurement

| Decision | Evidence and consequence |
|---|---|
| Reuse the renderer through wgpu's browser backend | The WASM target selects `webgpu` and WGSL with the same Rust dispatch, ABI and history code. The target's async queue callbacks cap outstanding work at two submissions. Browser canvas presentation runs under the browser event loop. [wgpu WebGPU backend](https://docs.rs/wgpu/30.0.2/wgpu/#webgpu) · [WebGPU queue timeline](https://www.w3.org/TR/webgpu/#programming-model-timelines) |
| Validate the actual device and pipeline | A secure context can expose `navigator.gpu` and still fail to provide a suitable adapter or device. Creation scopes capture validation, internal and allocation failures. The GPU loss callback returns the visitor to the static render and releases the failed session. [Chrome WebGPU troubleshooting](https://developer.chrome.com/docs/web-platform/webgpu/troubleshooting-tips) · [WebGPU device loss](https://www.w3.org/TR/webgpu/#dom-gpudevice-lost) · [wgpu error scopes](https://docs.rs/wgpu/latest/wgpu/struct.Device.html#method.push_error_scope) |
| Keep startup lazy | Trunk 0.22.2 pins the output toolchain and emits a web-target module through its worker asset pipeline. The page imports that module on the main thread after Start. The hashed entry script contributes the asset revision for the module and WASM URL. HTML and the locally rendered Cornell PNG work with script loading disabled. [Trunk 0.22.2 release](https://github.com/trunk-rs/trunk/releases/tag/v0.22.2) · [Trunk asset pipeline](https://trunk-rs.github.io/trunk/guide/assets/) |
| Measure browser delivery and motion separately | Record same-origin Resource Timing `transferSize` from a cold localhost visit before and after Start. Time click to the first completed submitted frame. Record motion from submissions issued by the browser's animation frame callback and retain the intervals and sample counts. These durations describe the tested browser and delivery profile. [Resource Timing specification](https://www.w3.org/TR/resource-timing/#dom-performanceresourcetiming-transfersize) · [HTML animation frame model](https://html.spec.whatwg.org/multipage/imagebitmap-and-animations.html#animation-frames) |
| Separate build and publication | GitHub Pages project sites normally use a repository-name subpath. The workflow builds and checks the corresponding bundle for every push, and public deployment requires its manual input and a configured Pages source. [Pages site types](https://docs.github.com/en/pages/getting-started-with-github-pages/what-is-github-pages) · [Pages Actions workflow](https://docs.github.com/en/pages/getting-started-with-github-pages/using-custom-workflows-with-github-pages) |

## Stage 7 · Comparison methods

| Decision | Evidence and boundary |
|---|---|
| Approximate the Cornell emitter by a sampled spot grid | three.js `RectAreaLight` evaluates area illumination with a different material model and provides no shadow maps. Nine spotlights at equal-area patch centers provide inverse-square direct lighting and nine bounded PCF visibility tests. The stock angular smoothstep is an approximation to the emitter cosine. The grid has a single intensity multiplier fitted to the direct-only neutral patch. The convex room shell can only be an endpoint of an interior segment, so the two blocks are the shadow casters. [RectAreaLight notes](https://threejs.org/docs/pages/RectAreaLight.html) · [r180 spot attenuation](https://raw.githubusercontent.com/mrdoob/three.js/r180/src/renderers/shaders/ShaderChunk/lights_pars_begin.glsl.js) · [r180 shadow focus](https://raw.githubusercontent.com/mrdoob/three.js/r180/src/lights/SpotLightShadow.js) |
| Share the display transform and quantify model agreement | Both paths use exposure 1, per-channel Reinhard and sRGB. Lumen averages linear radiance before this transfer. WebGL uses 4× MSAA on the raster image. PSNR uses bounded display-linear RGB; CIEDE2000 compares D50-adapted Lab using the 34 published cases. Independent reference splits check whether a ranking survives differences in the Monte Carlo reference itself. The chosen reference represents Lumen's finite-bounce transport policy. [r180 Reinhard implementation](https://raw.githubusercontent.com/mrdoob/three.js/r180/src/renderers/shaders/ShaderChunk/tonemapping_pars_fragment.glsl.js) · [W3C Color 4 conversions](https://www.w3.org/TR/css-color-4/#color-conversion-code) · [Sharma, Wu and Dalal](https://hajim.rochester.edu/ece/sites/gsharma/ciede2000/) |
| Bound submissions and separate GPU queries from pacing | Browser animation callbacks are display-paced. Lumen caps its in-flight queue at two frames and WebGL applies the same bound with polled fences. Native timestamps cover a compute pass. The WebGL probe uses disjoint timer queries outside the timing run, with a separate query per sampled pose and rejection on disjoint clocks. WebGPU probes depend on the selected device's timestamp-query feature. [HTML animation frame callbacks](https://html.spec.whatwg.org/multipage/imagebitmap-and-animations.html#animation-frames) · [Khronos timer query extension](https://registry.khronos.org/webgl/extensions/EXT_disjoint_timer_query_webgl2/) · [WebGPU timestamp queries](https://www.w3.org/TR/webgpu/#timestamp-query) |
| Measure Sponza without a window | The offscreen path reuses the camera and trace/display passes, two-frame queue limit, and Metal timestamp instrumentation. The display pass writes an sRGB texture instead of a swapchain image. Its host clock is submission return. The earlier window cohort uses presentation return, so each clock has its own row. |
