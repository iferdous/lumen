const ui = Object.fromEntries(
  ["viewport", "still", "canvas", "status", "start", "preview", "live-tools",
    "render-state", "sample-readout", "refine-help", "touch-movement", "settings", "scale", "reset",
    "normals", "adapter-name", "resolution", "samples", "interval"].map(id => [id, document.getElementById(id)]),
);
const benchmarkPage = new URLSearchParams(location.search).get("benchmark") === "1";
const keys = new Map([["KeyW", 1], ["KeyS", 2], ["KeyA", 4], ["KeyD", 8], ["KeyQ", 16], ["KeyE", 32]]);
const lookKeys = new Set(["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"]);
const looking = new Set();
const revision = new URL(import.meta.url).pathname.split("/").pop();
const messages = {
  secure: "To explore the scene, open this page over HTTPS or on localhost.",
  unavailable: "This browser can show the still render. For camera controls, open the page in a browser with WebGPU enabled.",
  wasm: "The viewer files could not load. Check the connection and retry.",
  adapter: "The browser couldn’t find a compatible GPU. Retry, or check that hardware acceleration is enabled.",
  device: "The viewer couldn’t connect to the GPU. Retry to reconnect.",
  limits: "This GPU does not meet the viewer’s requirements. Try another device.",
  pipeline: "The GPU couldn’t start the renderer. Retry, or try another browser.",
  lost: "The GPU connection was lost. Retry to restart the viewer.",
  surface: "The canvas could not be presented. Retry to reconnect.",
};
const capabilityErrors = new Set(["secure", "unavailable", "limits"]);
let engine;
let bindings;
let attempt = 0;
let raf;
let started;
let benchmark;
let resizePending = false;
let dimensions;
let pressed = 0;
let tapMovement = 0;
let pointer;
let mouseX = 0;
let mouseY = 0;
let rafTime;
let lastSubmit;
let frameInterval;
let moving = false;
let updateAt = 0;
let completedAt = 0;
let lastCompleted = 0;
let normals = false;
let firstFrameMs;
let adapter = "";

function status(state, text, category = "") {
  ui.status.dataset.state = state;
  ui.status.dataset.category = category;
  ui.status.textContent = text;
}

function screenSize() {
  if (benchmarkPage) return { width: 800, height: 600, filmWidth: 800, filmHeight: 600, dpr: devicePixelRatio };
  const rect = ui.viewport.getBoundingClientRect();
  if (rect.width === 0 || rect.height === 0) return null;
  const dpr = devicePixelRatio || 1;
  const width = Math.max(1, Math.min(8192, Math.round(rect.width * dpr)));
  const height = Math.max(1, Math.min(8192, Math.round(rect.height * dpr)));
  const units = Math.max(1, Math.floor(Math.min(width / 4, height / 3, 200) * Number(ui.scale.value)));
  return { width, height, filmWidth: units * 4, filmHeight: units * 3, dpr };
}

function replaceCanvas() {
  const canvas = ui.canvas.cloneNode(false);
  ui.canvas.replaceWith(canvas);
  ui.canvas = canvas;
}

function clearInput() {
  pressed = 0;
  looking.clear();
  tapMovement = 0;
  if (pointer && ui.canvas.hasPointerCapture(pointer.id)) ui.canvas.releasePointerCapture(pointer.id);
  pointer = undefined;
  mouseX = 0;
  mouseY = 0;
}

function stop() {
  cancelAnimationFrame(raf);
  clearInput();
  benchmark?.reject(new Error("The viewer stopped during the benchmark."));
  benchmark = undefined;
  engine?.free();
  engine = undefined;
  ui.viewport.classList.remove("live");
  ui.still.hidden = false;
  ui.canvas.setAttribute("aria-hidden", "true");
  ui.canvas.tabIndex = -1;
  ui.preview.hidden = false;
  ui["live-tools"].hidden = true;
  ui.settings.open = false;
  ui["touch-movement"].open = false;
  ui.start.disabled = false;
  ui.start.textContent = "Start viewer";
  delete ui.start.dataset.action;
  normals = false;
  ui.normals.setAttribute("aria-pressed", "false");
  rafTime = undefined;
  lastSubmit = undefined;
  frameInterval = undefined;
  moving = false;
  updateAt = 0;
  lastCompleted = 0;
}

function errorCategory(error) {
  const text = String(error).toLowerCase();
  if (text.includes("device lost") || text.startsWith("lost:")) return "lost";
  if (text.includes("limits:") || text.includes("required limit") || text.includes("requested limit")) return "limits";
  return ["adapter", "device", "pipeline", "surface"].find(kind => text.startsWith(kind + ":")) || "pipeline";
}

function fail(kind, detail) {
  const focus = document.activeElement;
  const restoreFocus = focus === ui.canvas || focus === ui.start
    || focus === document.body || ui["live-tools"].contains(focus);
  stop();
  status("error", messages[kind], kind);
  ui.start.hidden = capabilityErrors.has(kind);
  ui.start.textContent = "Retry viewer";
  if (restoreFocus) (ui.start.hidden ? ui.status : ui.start).focus({ preventScroll: true });
  if (detail) console.warn("Lumen", kind, String(detail));
}

async function loadModule() {
  if (bindings) return bindings;
  const url = new URL("./renderer/lumen-web.js", import.meta.url);
  const wasm = new URL("./renderer/lumen-web_bg.wasm", import.meta.url);
  // The app script has a Trunk content hash. A fresh attempt also bypasses a failed module import.
  for (const asset of [url, wasm]) {
    asset.searchParams.set("release", revision);
    if (attempt > 1) asset.searchParams.set("retry", String(attempt));
  }
  const candidate = await import(url.href);
  await candidate.default({ module_or_path: wasm.href });
  bindings = candidate;
  return bindings;
}

async function start() {
  if (engine) {
    stop();
    status("static", "Viewer stopped. Showing the still render.");
    ui.start.focus({ preventScroll: true });
    return;
  }
  if (!isSecureContext) return fail("secure");
  if (!navigator.gpu) return fail("unavailable");
  attempt += 1;
  started = performance.now();
  firstFrameMs = undefined;
  ui.start.disabled = true;
  ui.start.textContent = "Starting…";
  status("loading", "Loading viewer files…");
  let module;
  try {
    module = await loadModule();
  } catch (error) {
    return fail("wasm", error);
  }
  status("loading", "Connecting to the graphics device…");
  try {
    dimensions = screenSize();
    if (!dimensions) throw new Error("surface: empty viewport");
    replaceCanvas();
    ui.canvas.width = dimensions.width;
    ui.canvas.height = dimensions.height;
    engine = await module.BrowserViewer.open(ui.canvas, dimensions.filmWidth, dimensions.filmHeight);
    adapter = engine.adapter();
    resizePending = true;
    completedAt = performance.now();
    raf = requestAnimationFrame(frame);
  } catch (error) {
    fail(errorCategory(error), error);
  }
}

function reveal(now) {
  firstFrameMs = now - started;
  ui.viewport.classList.add("live");
  ui.still.hidden = true;
  ui.canvas.removeAttribute("aria-hidden");
  ui.canvas.tabIndex = 0;
  ui.preview.hidden = true;
  ui["live-tools"].hidden = false;
  ui.start.disabled = false;
  ui.start.textContent = "Stop viewer";
  ui.start.dataset.action = "stop";
  ui["adapter-name"].textContent = adapter.trim().replace(/^unknown$/i, "") || "—";
  status("live", "Interactive viewer ready.");
  if (document.activeElement === document.body || document.activeElement === ui.start) {
    ui.canvas.focus({ preventScroll: true });
  }
}

function resize(next) {
  if (next.width !== dimensions.width || next.height !== dimensions.height
    || next.filmWidth !== dimensions.filmWidth || next.filmHeight !== dimensions.filmHeight) {
    engine.resize(next.width, next.height, next.filmWidth, next.filmHeight);
  }
  dimensions = next;
}

function updateReadout(now) {
  const refining = engine.needs_sample();
  const samples = engine.samples();
  const activeMovement = moving && samples === 1;
  const phase = normals ? "Surface normals" : activeMovement ? "Moving" : refining ? "Refining" : "Settled";
  if (now < updateAt && ui["render-state"].textContent === phase) return;
  ui["render-state"].textContent = phase;
  ui["sample-readout"].hidden = normals;
  ui["refine-help"].hidden = normals;
  ui.samples.textContent = String(samples);
  ui.resolution.textContent = `${dimensions.filmWidth} × ${dimensions.filmHeight}`;
  const drawing = activeMovement || refining;
  ui.interval.textContent = drawing && frameInterval !== undefined ? `${frameInterval.toFixed(1)} ms` : "—";
  updateAt = now + 130;
}

function frame(now) {
  try {
    engine.check();
    if (resizePending || dimensions.dpr !== devicePixelRatio) {
      resizePending = false;
      const next = screenSize();
      if (!next) { raf = requestAnimationFrame(frame); return; }
      resize(next);
    }
    const dt = rafTime === undefined ? 1 / 60 : Math.min((now - rafTime) / 1000, 0.15);
    rafTime = now;
    const elapsed = benchmark ? (now - (benchmark.start ??= now)) / 1000 : undefined;
    if (benchmark && elapsed >= benchmark.warmup + benchmark.seconds) {
      finishBenchmark();
    }
    const movement = benchmark ? 0 : pressed | tapMovement;
    const path = benchmark ? elapsed - benchmark.warmup : undefined;
    const turn = dt * 280;
    const dx = mouseX + turn * (Number(looking.has("ArrowRight")) - Number(looking.has("ArrowLeft")));
    const dy = mouseY + turn * (Number(looking.has("ArrowDown")) - Number(looking.has("ArrowUp")));
    const submittedFrame = engine.draw(tapMovement ? Math.max(dt, 0.12) : dt, movement, dx, dy, path);
    if (submittedFrame) {
      const submitted = performance.now();
      moving = Boolean(movement || dx || dy || path !== undefined);
      tapMovement = 0;
      mouseX = 0;
      mouseY = 0;
      if (benchmark && path >= 0) benchmark.frames.push([submitted - benchmark.start - 1000 * benchmark.warmup, engine.samples()]);
      frameInterval = lastSubmit === undefined ? undefined : submitted - lastSubmit;
      lastSubmit = submitted;
    }
    const completed = engine.completed();
    if (!submittedFrame && completed === lastCompleted && !engine.needs_sample()) lastSubmit = undefined;
    if (completed !== lastCompleted) {
      lastCompleted = completed;
      completedAt = performance.now();
      if (firstFrameMs === undefined) reveal(completedAt);
      updateReadout(now);
    } else if (firstFrameMs === undefined && now - completedAt > 12000) {
      throw new Error("surface: no completed first frame");
    }
    raf = requestAnimationFrame(frame);
  } catch (error) {
    fail(errorCategory(error), error);
  }
}

function reset() {
  if (!engine) return;
  try {
    engine.reset();
  } catch (error) {
    fail(errorCategory(error), error);
  }
}

function toggleNormals(force = !normals) {
  if (!engine) return;
  normals = force;
  engine.set_normals(normals);
  ui.normals.setAttribute("aria-pressed", String(normals));
}

ui.start.hidden = false;
if (benchmarkPage) {
  ui.scale.value = "1";
  ui.scale.disabled = true;
}
ui.start.addEventListener("click", start);
ui.scale.addEventListener("change", () => { resizePending = true; });
ui.reset.addEventListener("click", reset);
ui.normals.addEventListener("click", () => toggleNormals());
ui["touch-movement"].addEventListener("click", event => {
  const button = event.target.closest("button[data-move]");
  if (button && engine && !benchmark) tapMovement |= Number(button.dataset.move);
});
new ResizeObserver(() => { resizePending = true; }).observe(ui.viewport);
window.addEventListener("blur", clearInput);
document.addEventListener("visibilitychange", () => {
  clearInput();
  rafTime = undefined;
  lastSubmit = undefined;
  if (document.hidden && benchmark) {
    benchmark.reject(new Error("The browser tab became hidden during measurement."));
    benchmark = undefined;
  }
});

ui.viewport.addEventListener("keydown", event => {
  if (event.target !== ui.canvas || !engine || benchmark || event.metaKey || event.ctrlKey || event.altKey) return;
  if (keys.has(event.code)) {
    pressed |= keys.get(event.code);
    event.preventDefault();
  } else if (lookKeys.has(event.code)) {
    looking.add(event.code);
    event.preventDefault();
  } else if (event.code === "Space" || event.code === "KeyR") {
    event.preventDefault();
    if (!event.repeat) (event.code === "Space" ? toggleNormals() : reset());
  }
});
ui.viewport.addEventListener("keyup", event => {
  if (event.target !== ui.canvas) return;
  if (keys.has(event.code)) pressed &= ~keys.get(event.code);
  else if (!looking.delete(event.code)) return;
  event.preventDefault();
});
ui.viewport.addEventListener("focusout", clearInput);
ui.viewport.addEventListener("pointerdown", event => {
  if (event.target !== ui.canvas || !engine || benchmark || event.button !== 0 || pointer) return;
  ui.canvas.focus({ preventScroll: true });
  ui.canvas.setPointerCapture(event.pointerId);
  pointer = { id: event.pointerId, x: event.clientX, y: event.clientY };
});
ui.viewport.addEventListener("pointermove", event => {
  if (pointer?.id !== event.pointerId) return;
  mouseX += event.clientX - pointer.x;
  mouseY += event.clientY - pointer.y;
  pointer.x = event.clientX;
  pointer.y = event.clientY;
});
for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
  ui.viewport.addEventListener(type, event => {
    if (event.pointerId === pointer?.id) pointer = undefined;
  });
}

function finishBenchmark() {
  const { warmup, seconds, frames, resolve, reject } = benchmark;
  benchmark = undefined;
  if (frames.length < 2) {
    reject(new Error("Too few frames to calculate meaningful intervals."));
    return;
  }
  const intervals = frames.slice(1).map(([time], i) => time - frames[i][0]).sort((a, b) => a - b);
  const n = intervals.length;
  const median = (intervals[(n - 1) >> 1] + intervals[n >> 1]) / 2;
  resolve({
    ...telemetry(), cameraPath: "native-v1", scene: "cornell",
    bounceCap: 3, seed: 42, workgroup: 8, sppPerMovingFrame: 1,
    warmupSeconds: warmup, measurementSeconds: seconds,
    frameColumns: ["submittedElapsedMs", "samples"], frames,
    medianMs: median, p95Ms: intervals[Math.ceil(n * 0.95) - 1],
    fpsFromMedian: 1000 / median,
    timing: "browser requestAnimationFrame loop; host submission intervals",
  });
}

function telemetry() {
  return { adapter, firstFrameMs, dimensions, browser: navigator.userAgent };
}

if (benchmarkPage) {
  window.lumenBenchmark = {
    telemetry,
    run({ seconds = 60, warmup = 10 } = {}) {
      if (!engine || firstFrameMs === undefined || document.hidden || benchmark) {
        return Promise.reject(new Error("Start the viewer in a visible tab before measuring."));
      }
      if (!Number.isFinite(seconds) || seconds <= 0 || !Number.isFinite(warmup) || warmup < 0) {
        return Promise.reject(new Error("Invalid benchmark duration."));
      }
      clearInput();
      toggleNormals(false);
      reset();
      return new Promise((resolve, reject) => {
        benchmark = { seconds, warmup, frames: [], resolve, reject };
      });
    },
  };
}
