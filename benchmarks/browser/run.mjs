const canvas = document.querySelector("#film");
const status = document.querySelector("#status");
const json = async name => {
  const response = await fetch(name);
  if (!response.ok) throw new Error(`${name}: ${response.status}`);
  return response.json();
};
const nextFrame = () => new Promise(requestAnimationFrame);
const elapsedStart = performance.now();
const extent = [canvas.width, canvas.height];
const [fixture, protocol] = await Promise.all([json("fixture.json"), json("settings.json")]);
const cameraTable = async () => {
  const response = await fetch(fixture.camera_file);
  if (!response.ok) throw new Error("Camera table unavailable");
  const bytes = new DataView(await response.arrayBuffer());
  const columns = fixture.camera_columns.length;
  if (bytes.byteLength !== fixture.cycle_ticks * columns * 4) throw new Error("Camera table size mismatch");
  return Float32Array.from({ length: bytes.byteLength / 4 }, (_, i) => bytes.getFloat32(i * 4, true));
};
const tickFor = seconds => ((Math.round(seconds * protocol.pose_tick_hz) % fixture.cycle_ticks)
  + fixture.cycle_ticks) % fixture.cycle_ticks;
const secondsFor = tick => tick / protocol.pose_tick_hz;
const assertVisible = () => {
  if (document.visibilityState !== "visible" || !document.hasFocus()) throw new Error("Benchmark tab lost visibility or focus");
};
const assertExtent = () => {
  const rect = canvas.getBoundingClientRect();
  if (devicePixelRatio !== 1 || extent[0] !== rect.width || extent[1] !== rect.height
    || extent[0] !== canvas.width || extent[1] !== canvas.height
    || extent.some((n, i) => n !== fixture.extent[i] || n !== protocol.extent[i])) {
    throw new Error("Canvas, DPR or fixture extent changed");
  }
};
async function waitUntil(predicate) {
  const start = performance.now();
  while (!predicate()) {
    if (performance.now() - start > 10000) throw new Error("Timed out waiting for a browser frame");
    await nextFrame();
  }
}

async function openLumen() {
  const bindings = await import("../renderer/lumen-web.js");
  await bindings.default();
  const engine = await bindings.BrowserViewer.open(canvas, ...extent, false);
  let pending = 0;
  const submit = (tick, accumulate = false) => {
    engine.check();
    if (!engine.draw(1 / 60, 0, 0, 0, accumulate ? undefined : secondsFor(tick))) return false;
    pending++;
    return true;
  };
  return {
    submit,
    pending: () => pending - engine.completed(),
    samples: () => engine.samples(),
    metadata: { backend: "WebGPU", renderer: engine.adapter(), packedTriangles: engine.packed_triangles() },
    async profile(ticks) {
      const milliseconds = [];
      for (const tick of ticks) {
        const sample = await engine.profile_sample(secondsFor(tick));
        if (sample === undefined) return { reason: "WebGPU timestamp-query unavailable" };
        milliseconds.push(sample);
      }
      return { scope: "WebGPU path-tracing compute pass", milliseconds };
    },
  };
}

let renderer;
let method;
let readyAt;
window.stage7 = {
  async open(engine, scale = 1) {
    assertExtent();
    if (renderer) throw new Error("Open a fresh page for each capture or run");
    method = engine;
    const started = performance.now();
    if (engine === "lumen") {
      renderer = await openLumen();
    } else if (engine === "three") {
      const { openThree } = await import("./three-baseline.mjs");
      renderer = await openThree(canvas, fixture, await cameraTable(), protocol.webgl, scale);
    } else throw new Error("Unknown benchmark renderer");
    // Populate static shadow maps and complete the first surface submission before timing.
    await waitUntil(() => renderer.submit(fixture.cycle_ticks - 1));
    await waitUntil(() => renderer.pending() === 0);
    readyAt = performance.now();
    status.textContent = method === "lumen" ? "Lumen WebGPU" : "three.js WebGL2";
    return {
      ...renderer.metadata,
      setupMs: readyAt - started,
      navigationToReadyMs: readyAt - elapsedStart,
      extent,
      dpr: devicePixelRatio,
    };
  },
  async capture(seconds, spp) {
    assertExtent();
    const tick = tickFor(seconds);
    await waitUntil(() => renderer.submit(tick));
    await waitUntil(() => renderer.pending() === 0);
    if (method === "lumen") {
      if (renderer.samples() !== 1) throw new Error("Changed capture pose did not restart history");
      while (renderer.samples() < spp) {
        await waitUntil(() => renderer.submit(tick, true));
        await waitUntil(() => renderer.pending() === 0);
      }
    }
    await nextFrame();
    return { tick, spp: renderer.samples() };
  },
  async mask(seconds) {
    renderer.mask(tickFor(seconds));
    await waitUntil(() => renderer.pending() === 0);
    await nextFrame();
  },
  async measure(warmup, seconds) {
    const frames = [];
    const skipped = { repeatedTick: 0, noSubmission: 0 };
    let lastTick;
    const start = await nextFrame();
    while (true) {
      const now = await nextFrame();
      assertVisible();
      const elapsed = (now - start) / 1000 - warmup;
      if (elapsed >= seconds) break;
      const tick = tickFor(elapsed);
      if (tick === lastTick) {
        if (elapsed >= 0) skipped.repeatedTick++;
        continue;
      }
      const begin = performance.now();
      if (!renderer.submit(tick)) {
        if (elapsed >= 0) skipped.noSubmission++;
        continue;
      }
      const end = performance.now();
      lastTick = tick;
      if (elapsed >= 0) frames.push([end - start - warmup * 1000, tick, end - begin, renderer.samples()]);
    }
    await waitUntil(() => renderer.pending() === 0);
    assertExtent();
    return { frames, skipped };
  },
  profile() {
    const ticks = Array.from({ length: 31 }, (_, i) => (i + 1) * 137 % fixture.cycle_ticks);
    return renderer.profile(ticks, nextFrame);
  },
};
