import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const [mode = "checks", address = "http://127.0.0.1:8765/lumen/", output = "out/stage-5"] = process.argv.slice(2);
const lib = resolve(process.env.LUMEN_PLAYWRIGHT || ".cache/node/node_modules/playwright-core/index.mjs");
const { chromium, firefox, webkit } = await import(pathToFileURL(lib));
const chrome = process.env.LUMEN_CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const headless = process.env.LUMEN_HEADLESS === "1";
const viewport = { width: 1440, height: 1040 };
mkdirSync(output, { recursive: true });

const save = (name, data) => writeFileSync(resolve(output, name), JSON.stringify(data, null, 2) + "\n");
const shot = (page, name) => page.screenshot({ path: resolve(output, name), scale: "css", fullPage: true });
const hash = bytes => createHash("sha256").update(bytes).digest("hex");
const state = (page, wanted, category = "") => page.waitForFunction(
  ([wanted, category]) => {
    const status = document.querySelector("#status");
    return status.dataset.state === wanted && (!category || status.dataset.category === category);
  }, [wanted, category], { timeout: 20000 },
);
const button = (page, name) => page.getByRole("button", { name, exact: true });
const sampleIs = (page, name, expected) => page.waitForFunction(
  ([id, value]) => document.getElementById(id).textContent === value, [name, expected],
);
const stillVisible = async page => {
  await page.waitForFunction(() => document.querySelector("#still").naturalWidth === 400);
  assert(await page.locator("#still").isVisible());
  assert(!(await page.locator("#canvas").isVisible()));
};
const begin = async page => {
  await button(page, "Start viewer").click();
  await state(page, "live");
  assert(!(await page.locator("#still").isVisible()));
};
const restore = async page => {
  await button(page, "Retry viewer").click();
  await state(page, "live");
  assert(await page.locator("#canvas").isVisible());
};

async function inPage(browser, action, init, url = address, options = {}) {
  const context = await browser.newContext({ viewport, deviceScaleFactor: 2, ...options });
  try {
    if (init) await context.addInitScript(init);
    const page = await context.newPage();
    return await action(page, context, url);
  } finally {
    await context.close();
  }
}

async function failCheck(browser, category, init, screenshot) {
  return inPage(browser, async (page, _, url) => {
    await page.goto(url);
    await stillVisible(page);
    await button(page, "Start viewer").click();
    await state(page, "error", category);
    await stillVisible(page);
    assert(!(await button(page, "Reset camera").isVisible()));
    if (["secure", "unavailable", "limits"].includes(category)) {
      assert(!(await button(page, "Retry viewer").isVisible()));
      assert.equal(await page.evaluate(() => document.activeElement.id), "status");
    } else {
      assert(await button(page, "Retry viewer").isEnabled());
    }
    if (screenshot) await shot(page, screenshot);
    return page.locator("#status").textContent();
  }, init);
}

async function verify(browser, fallbackOnly) {
  const checks = {};
  checks.noJavaScript = await inPage(browser, async (page, _, url) => {
    await page.goto(url);
    await stillVisible(page);
    assert(await page.getByRole("heading", { name: "Cornell Box", exact: true }).isVisible());
    assert(!(await button(page, "Start viewer").isVisible()));
    return true;
  }, undefined, address, { javaScriptEnabled: false });
  checks.noWebGPU = await failCheck(browser, "unavailable", () => {
    Object.defineProperty(Navigator.prototype, "gpu", { value: undefined, configurable: true });
  }, "fallback.png");
  checks.insecure = await failCheck(browser, "secure", () => {
    Object.defineProperty(globalThis, "isSecureContext", { value: false, configurable: true });
  });
  if (fallbackOnly) return checks;
  checks.adapter = await failCheck(browser, "adapter", () => {
    GPU.prototype.requestAdapter = () => Promise.resolve(null);
  });
  checks.device = await failCheck(browser, "device", () => {
    GPUAdapter.prototype.requestDevice = () => Promise.reject(new Error("Device creation failed in the test."));
  });
  checks.limits = await failCheck(browser, "limits", () => {
    const requestDevice = GPUAdapter.prototype.requestDevice;
    GPUAdapter.prototype.requestDevice = function(descriptor) {
      const requiredLimits = {
        ...descriptor.requiredLimits,
        maxStorageBufferBindingSize: this.limits.maxStorageBufferBindingSize + 256,
      };
      return requestDevice.call(this, { ...descriptor, requiredLimits });
    };
  });
  checks.pipeline = await failCheck(browser, "pipeline", () => {
    const create = GPUDevice.prototype.createShaderModule;
    GPUDevice.prototype.createShaderModule = function(descriptor) {
      return create.call(this, { ...descriptor, code: "invalid WGSL token at module scope" });
    };
  }, "pipeline-fallback.png");
  checks.wasm = await inPage(browser, async (page, _, url) => {
    await page.route("**/lumen-web_bg.wasm**", route => route.abort());
    await page.goto(url);
    await stillVisible(page);
    await button(page, "Start viewer").click();
    await state(page, "error", "wasm");
    await stillVisible(page);
    await page.unroute("**/lumen-web_bg.wasm**");
    await restore(page);
    return "Fallback remained visible and a fresh retry rendered.";
  });
  checks.lost = await inPage(browser, async (page, _, url) => {
    await page.goto(url);
    await begin(page);
    await page.evaluate(() => window.testDevice.destroy());
    await state(page, "error", "lost");
    await stillVisible(page);
    assert.equal(await page.evaluate(() => document.activeElement.id), "start");
    await shot(page, "device-lost.png");
    await restore(page);
    return "Destroying the real device restored the still. Retry created a new device.";
  }, () => {
    const requestDevice = GPUAdapter.prototype.requestDevice;
    GPUAdapter.prototype.requestDevice = async function(descriptor) {
      window.testDevice = await requestDevice.call(this, descriptor);
      return window.testDevice;
    };
  });
  checks.controls = await inPage(browser, async (page, _, url) => {
    const issues = [];
    const requested = [];
    page.on("pageerror", error => issues.push(String(error)));
    page.on("request", req => requested.push(req.url()));
    await page.goto(url, { waitUntil: "load" });
    await stillVisible(page);
    assert(!requested.some(url => url.includes("/renderer/")), "WASM loaded before opt-in");
    assert(!(await page.locator("#settings").isVisible()));
    await shot(page, "desktop-still.png");
    const canvas = page.locator("#canvas");
    await begin(page);
    await sampleIs(page, "resolution", "600 × 450");
    assert(await page.evaluate(() => document.activeElement.id === "canvas"));
    await page.keyboard.press("Space");
    await sampleIs(page, "samples", "1");
    assert.equal(await page.locator("#normals").getAttribute("aria-pressed"), "true");
    await sampleIs(page, "render-state", "Surface normals");
    assert(!(await page.locator("#refine-help").isVisible()));
    const pixels = async () => hash(await canvas.screenshot({
      scale: "css", style: "canvas { outline: none !important; }",
    }));
    const initial = await pixels();
    const rect = await canvas.boundingBox();
    await page.mouse.move(rect.x + rect.width * 0.4, rect.y + rect.height * 0.45);
    await page.mouse.down();
    try {
      await page.mouse.move(rect.x + rect.width * 0.46, rect.y + rect.height * 0.47, { steps: 5 });
    } finally { await page.mouse.up(); }
    await page.waitForTimeout(180);
    assert.notEqual(await pixels(), initial);
    await button(page, "Reset camera").click();
    await page.waitForTimeout(150);
    const resetPose = await pixels();
    await canvas.focus();
    await page.keyboard.down("ArrowRight");
    await page.waitForTimeout(150);
    await page.keyboard.up("ArrowRight");
    await page.waitForTimeout(100);
    assert.notEqual(await pixels(), resetPose, "Arrow key did not rotate the camera");
    await page.keyboard.press("r");
    await page.waitForTimeout(100);
    assert.equal(await pixels(), resetPose);
    await page.keyboard.down("w");
    await page.waitForTimeout(260);
    await page.keyboard.up("w");
    await page.waitForTimeout(100);
    const moved = await pixels();
    assert.notEqual(moved, resetPose);
    await button(page, "Reset camera").focus();
    assert(await page.evaluate(() => document.activeElement.id === "reset"));
    await page.keyboard.down("w");
    await page.waitForTimeout(160);
    await page.keyboard.up("w");
    assert.equal(await pixels(), moved, "Camera moved when canvas lacked focus");
    await button(page, "Reset camera").click();
    await canvas.focus();
    await page.keyboard.press("Space");
    await page.waitForFunction(() => Number(document.querySelector("#samples").textContent) >= 2);
    await page.keyboard.down("w");
    await sampleIs(page, "render-state", "Moving");
    await page.keyboard.up("w");
    await sampleIs(page, "render-state", "Refining");
    assert(await page.locator("#refine-help").isVisible());
    await page.locator("#settings > summary").click();
    const select = page.locator("#scale");
    for (const [value, extent] of [["0.5", "400 × 300"], ["1", "800 × 600"], ["0.75", "600 × 450"]]) {
      await select.selectOption(value);
      await sampleIs(page, "resolution", extent);
    }
    await sampleIs(page, "render-state", "Settled");
    await sampleIs(page, "samples", "128");
    await sampleIs(page, "interval", "—");
    await shot(page, "desktop-settings.png");
    await page.locator("#settings > summary").click();
    await shot(page, "live.png");
    await page.setViewportSize({ width: 390, height: 844 });
    await sampleIs(page, "resolution", "536 × 402");
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await page.waitForFunction(() => Number(document.querySelector("#samples").textContent) >= 16);
    await shot(page, "mobile-layout.png");
    await button(page, "Stop viewer").click();
    await stillVisible(page);
    await page.reload({ waitUntil: "load" });
    await stillVisible(page);
    await begin(page);
    assert.deepEqual(issues, []);
    return "Lazy load, focus, drag, arrows, WASD, reset, normals, render phases, scales, resize, stop, and subpath reload.";
  });
  checks.touch = await inPage(browser, async (page, context, url) => {
    await page.goto(url);
    await stillVisible(page);
    const start = await button(page, "Start viewer").boundingBox();
    assert(start.y + start.height <= 667, "Start is below the phone’s first screen");
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await shot(page, "mobile-still.png");
    await begin(page);
    await page.waitForFunction(() => Number(document.querySelector("#samples").textContent) >= 16);
    await shot(page, "mobile-live.png");
    await page.locator("#settings > summary").tap();
    await button(page, "Surface normals").tap();
    await page.locator("#settings > summary").tap();
    await sampleIs(page, "render-state", "Surface normals");
    await page.locator("#touch-movement > summary").tap();
    const canvas = page.locator("#canvas");
    const pixels = async () => hash(await canvas.screenshot({
      scale: "css", style: "canvas { outline: none !important; }",
    }));
    const still = await pixels();
    await button(page, "Forward").tap();
    await page.waitForTimeout(150);
    assert.notEqual(await pixels(), still, "Touch movement did not translate the camera");
    const moved = await pixels();
    const view = await canvas.boundingBox();
    const touch = await context.newCDPSession(page);
    const from = { x: Math.round(view.x + view.width / 2), y: Math.round(view.y + view.height / 2) };
    const to = { x: from.x + 40, y: from.y + 10 };
    await touch.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [from] });
    await touch.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [to] });
    await touch.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await page.waitForTimeout(150);
    assert.notEqual(await pixels(), moved, "Touch drag did not rotate the camera");
    await shot(page, "mobile-movement.png");
    return "First-fold Start, touch drag rotation, on-screen translation, and no horizontal overflow.";
  }, undefined, address, { viewport: { width: 390, height: 667 }, isMobile: true, hasTouch: true });
  return checks;
}

async function entries(page) {
  return page.evaluate(() => [...performance.getEntriesByType("navigation"), ...performance.getEntriesByType("resource")]
    .filter(entry => new URL(entry.name).origin === location.origin)
    .map(entry => ({
      path: new URL(entry.name).pathname, transferBytes: entry.transferSize,
      bodyBytes: entry.encodedBodySize, decodedBytes: entry.decodedBodySize,
    })));
}

async function measure(browser) {
  const runs = [];
  const durations = { seconds: 60, warmup: 10 };
  const trials = Number(process.env.LUMEN_TRIALS ?? 3);
  assert(Number.isInteger(trials) && trials > 0);
  const cdp = await browser.newBrowserCDPSession();
  const gpu = (await cdp.send("SystemInfo.getInfo")).gpu;
  await cdp.detach();
  const manifest = {
    browser: browser.version(), headless, adapterDetails: gpu.devices,
    graphicsBackend: gpu.auxAttributes?.glRenderer,
    webgpuStatus: gpu.featureStatus?.webgpu,
    sourceCommit: execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim(),
    sourceDirty: !!execFileSync("git", ["status", "--porcelain"], { encoding: "utf8" }).trim(),
    delivery: "localhost HTTP, cold browser context, cache disabled by CDP, no network throttling",
    viewport, deviceScaleFactor: 2, runs,
  };
  const power = () => process.platform === "darwin"
    ? execFileSync("pmset", ["-g", "batt"], { encoding: "utf8" }).split("\n")[0]
    : undefined;
  if (process.platform === "darwin") {
    manifest.host = [
      execFileSync("sw_vers", [], { encoding: "utf8" }).trim(),
      execFileSync("sysctl", ["-n", "hw.model", "machdep.cpu.brand_string", "hw.memsize"], { encoding: "utf8" }).trim(),
    ];
    manifest.lowPowerMode = execFileSync("pmset", ["-g", "custom"], { encoding: "utf8" })
      .split("\n").filter(line => /^(Battery Power:|AC Power:)|lowpowermode/.test(line)).map(line => line.trim());
  }
  for (let i = 0; i < trials; i++) {
    console.log(`Trial ${i + 1}/${trials}, 10 s warm-up and 60 s visible motion`);
    const powerBefore = power();
    const raw = await inPage(browser, async (page, context, url) => {
      const protocol = await context.newCDPSession(page);
      await protocol.send("Network.enable");
      await protocol.send("Network.setCacheDisabled", { cacheDisabled: true });
      await page.goto(url, { waitUntil: "load" });
      await stillVisible(page);
      const staticAssets = await entries(page);
      assert(!staticAssets.some(entry => entry.path.includes("/renderer/")));
      assert.equal(staticAssets.filter(entry => entry.path.endsWith("/cornell-stage-3.png")).length, 1);
      await begin(page);
      const loadAssets = await entries(page);
      assert(loadAssets.some(entry => entry.path.endsWith(".wasm") && entry.transferBytes > 0));
      const result = await page.evaluate(settings => window.lumenBenchmark.run(settings), durations);
      assert(result.frames.every(([, samples]) => samples === 1));
      assert(result.frames.at(-1)[0] >= 59000);
      assert.deepEqual(result.dimensions, { width: 800, height: 600, filmWidth: 800, filmHeight: 600, dpr: 2 });
      return { ...result, staticAssets, loadAssets };
    }, undefined, new URL("?benchmark=1", address).href);
    const rawFile = `browser-motion-${i + 1}.json`;
    save(rawFile, raw);
    const { frames, ...summary } = raw;
    runs.push({
      ...summary, frameCount: frames.length, rawFile,
      powerBefore, powerAfter: power(),
      rawSha256: hash(readFileSync(resolve(output, rawFile))),
      staticTransferBytes: raw.staticAssets.reduce((sum, entry) => sum + entry.transferBytes, 0),
      totalTransferBytes: raw.loadAssets.reduce((sum, entry) => sum + entry.transferBytes, 0),
    });
    console.log(`${frames.length} frames; ${raw.medianMs.toFixed(2)} ms median / ${raw.p95Ms.toFixed(2)} ms p95; first frame ${raw.firstFrameMs.toFixed(0)} ms`);
    save("browser-benchmarks.json", manifest);
  }
}

async function explore() {
  const matrix = [];
  for (const [name, engine] of [["Firefox", firefox], ["WebKit", webkit]]) {
    let browser;
    try {
      browser = await engine.launch({ headless });
      const result = await inPage(browser, async (page, _, url) => {
        const errors = [];
        page.on("console", message => { if (message.type() === "warning" || message.type() === "error") errors.push(message.text()); });
        page.on("pageerror", error => errors.push(String(error)));
        await page.goto(url, { waitUntil: "load" });
        await stillVisible(page);
        const gpu = await page.evaluate(() => Boolean(navigator.gpu));
        await button(page, "Start viewer").click();
        await page.waitForFunction(() => ["error", "live"].includes(document.querySelector("#status").dataset.state), null, { timeout: 18000 });
        const outcome = await page.locator("#status").getAttribute("data-state");
        if (outcome === "error") await stillVisible(page);
        await shot(page, `${name.toLowerCase()}-exploratory.png`);
        return { name, version: browser.version(), gpu, outcome, status: await page.locator("#status").textContent(), errors };
      });
      matrix.push(result);
    } catch (error) {
      matrix.push({ name, outcome: "unverified", detail: String(error) });
    } finally { await browser?.close(); }
  }
  save("exploratory.json", matrix);
  console.log(JSON.stringify(matrix, null, 2));
}

if (mode === "explore") {
  await explore();
} else {
  const browser = await chromium.launch({
    headless, executablePath: existsSync(chrome) ? chrome : undefined,
  });
  try {
    if (mode === "bench") {
      await measure(browser);
    } else {
      assert(["checks", "fallback-only"].includes(mode));
      const results = await verify(browser, mode === "fallback-only");
      save(`${mode}.json`, { browser: browser.version(), results });
      console.log(results);
    }
  } finally {
    await browser.close();
  }
}
