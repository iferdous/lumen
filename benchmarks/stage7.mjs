import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const [mode, rootUrl = "http://127.0.0.1:8767/lumen/benchmark/", output = "out/stage-7"] = process.argv.slice(2);
assert(["calibrate", "capture", "smoke", "measure"].includes(mode), "Choose calibrate, capture, smoke or measure");
const { chromium } = await import(pathToFileURL(resolve(".cache/stage7-node/node_modules/playwright-core/index.mjs")));
const protocol = JSON.parse(readFileSync("benchmarks/paths/stage7-v1.json"));
const chrome = process.env.LUMEN_CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const displayHz = Number(process.env.LUMEN_DISPLAY_HZ ?? 60);
assert(displayHz > 0 && Number.isFinite(displayHz));
const viewport = { width: 1000, height: 720 };
const directory = resolve(output);
mkdirSync(directory, { recursive: true });
const read = name => JSON.parse(readFileSync(join(directory, name)));
const write = (name, data) => writeFileSync(join(directory, name), JSON.stringify(data, null, 2) + "\n");
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const run = (...args) => execFileSync(args[0], args.slice(1), { encoding: "utf8" }).trim();
const power = () => process.platform === "darwin" ? run("pmset", "-g", "batt").split("\n")[0] : null;
const onMac = process.platform === "darwin";
const scale = mode === "calibrate"
  ? Number(process.argv[5] ?? 1)
  : read("calibration.json").light_scale;
assert(scale > 0 && Number.isFinite(scale));

function distribution(values) {
  assert(values.length > 0 && values.every(Number.isFinite), "Empty or invalid timing data");
  const sorted = [...values].sort((a, b) => a - b);
  const median = (sorted[(sorted.length - 1) >> 1] + sorted[sorted.length >> 1]) / 2;
  return { medianMs: median, p95Ms: sorted[Math.ceil(sorted.length * 0.95) - 1] };
}

const browser = await chromium.launch({ executablePath: chrome, headless: false });
async function inPage(action) {
  const context = await browser.newContext({ viewport, deviceScaleFactor: 1, colorScheme: "dark" });
  try {
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", error => errors.push(String(error)));
    page.on("console", message => { if (message.type() === "error") errors.push(message.text()); });
    const cdp = await context.newCDPSession(page);
    await cdp.send("Network.enable");
    await cdp.send("Network.setCacheDisabled", { cacheDisabled: true });
    await page.goto(rootUrl, { waitUntil: "load" });
    await page.bringToFront();
    await page.waitForFunction(() => !!window.stage7);
    const result = await action(page);
    assert.deepEqual(errors, []);
    return result;
  } finally {
    await context.close();
  }
}
const open = (page, engine) => page.evaluate(args => window.stage7.open(...args), [engine, scale]);
const shot = (page, name) => page.locator("#film").screenshot({ path: join(directory, name), scale: "css" });
const capture = (page, seconds, spp) => page.evaluate(args => window.stage7.capture(...args), [seconds, spp]);

async function captureImages() {
  const entries = [];
  for (const { id, seconds } of protocol.captures) {
    for (const [engine, spp] of [["three", null], ["lumen", 1], ["lumen", protocol.quality.settled_spp]]) {
      const name = `${id}-${engine}${spp === null ? "" : `-${spp}`}.png`;
      entries.push(await inPage(async page => {
        const metadata = await open(page, engine);
        const captured = await capture(page, seconds, spp);
        assert.equal(captured.spp, spp);
        const bytes = await shot(page, name);
        const entry = { id, seconds, engine, ...captured, name, sha256: sha(bytes), metadata };
        if (engine === "three") {
          const maskName = `${id}-three-mask.png`;
          await page.evaluate(seconds => window.stage7.mask(seconds), seconds);
          entry.mask = { name: maskName, sha256: sha(await shot(page, maskName)) };
        } else {
          entry.seed = protocol.quality.live_seed_after_setup;
        }
        return entry;
      }));
      console.log(`Captured ${name}`);
    }
  }
  write("captures.json", entries);
}

async function measure() {
  const smoke = mode === "smoke";
  const [trials, warmup, seconds] = smoke ? [1, 1, 2] : [3, 10, 60];
  const cdp = await browser.newBrowserCDPSession();
  const gpu = (await cdp.send("SystemInfo.getInfo")).gpu;
  await cdp.detach();
  const manifest = {
    protocol: protocol.id,
    createdAt: new Date().toISOString(),
    sourceCommit: run("git", "rev-parse", "HEAD"),
    trackedSourceDirty: !!run("git", "status", "--porcelain", "--untracked-files=no"),
    browser: browser.version(),
    graphicsBackend: gpu.auxAttributes?.glRenderer,
    webgpuStatus: gpu.featureStatus?.webgpu,
    host: onMac ? {
      os: run("sw_vers"),
      machine: run("sysctl", "-n", "hw.model", "machdep.cpu.brand_string", "hw.memsize"),
      powerMode: run("pmset", "-g", "custom").split("\n").filter(line => /^(Battery Power:|AC Power:)|lowpowermode/.test(line)).map(s => s.trim()),
    } : { platform: process.platform, architecture: process.arch },
    displayHz,
    warmupSeconds: warmup,
    measurementSeconds: seconds,
    viewport,
    lightScale: scale,
    calibrationSha256: sha(readFileSync(join(directory, "calibration.json"))),
    hashes: Object.fromEntries(await Promise.all(
      ["fixture.json", "camera.f32", "settings.json", "vendor/three.core.min.js", "vendor/three.module.min.js", "../renderer/lumen-web_bg.wasm"]
        .map(async name => {
          const response = await fetch(new URL(name, rootUrl));
          assert(response.ok, `Missing benchmark resource ${name}`);
          return [name, sha(Buffer.from(await response.arrayBuffer()))];
        }),
    )),
    runs: [],
    interrupted: [],
  };
  const manifestName = smoke ? "smoke-timing.json" : "browser-timing.json";
  for (let index = 1; index <= trials; index++) {
    const order = index % 2 ? ["lumen", "three"] : ["three", "lumen"];
    for (const engine of order) {
      for (let attempt = 1; attempt <= 2; attempt++) {
        const label = `${smoke ? "smoke" : "timing"}-${index}-${engine}${attempt === 2 ? "-retry" : ""}`;
        const before = power();
        console.log(`${label}: ${warmup}s warm-up, ${seconds}s measured`);
        try {
          const measured = await inPage(async page => {
            const metadata = await open(page, engine);
            const result = await page.evaluate(args => window.stage7.measure(...args), [warmup, seconds]);
            const profile = await page.evaluate(() => window.stage7.profile());
            const assets = await page.evaluate(() => performance.getEntriesByType("resource").map(entry => ({
              name: new URL(entry.name).pathname,
              bodyBytes: entry.encodedBodySize,
              transferBytes: entry.transferSize,
            })));
            return { metadata, profile, assets, ...result };
          });
          const frames = measured.frames;
          assert(frames.length > 2 && frames.at(-1)[0] >= (seconds - 1) * 1000, "Timing was interrupted");
          assert(frames.every(([, , , samples]) => samples === (engine === "lumen" ? 1 : null)));
          const intervals = frames.slice(1).map(([stamp], i) => stamp - frames[i][0]);
          assert(intervals.every(interval => interval > 0), "Submission timestamps are out of order");
          const data = {
            engine, index, attempt, utc: new Date().toISOString(),
            ...measured,
            frameColumns: ["submitElapsedMs", "cameraTick", "hostSubmitMs", "spp"],
            powerBefore: before, powerAfter: power(),
          };
          assert.equal(data.powerBefore, data.powerAfter, "Power source changed during measurement");
          const rawFile = `${label}.json`;
          write(rawFile, data);
          const pacing = distribution(intervals);
          const profile = data.profile.milliseconds?.length ? {
            scope: data.profile.scope,
            count: data.profile.milliseconds.length,
            ...distribution(data.profile.milliseconds),
          } : data.profile;
          manifest.runs.push({
            engine, index, rawFile, rawSha256: sha(readFileSync(join(directory, rawFile))),
            frameCount: frames.length, ...pacing, fpsFromMedian: 1000 / pacing.medianMs,
            hostSubmit: distribution(frames.map(frame => frame[2])),
            profile,
            missedRefreshIntervals: intervals.filter(ms => ms > 1.5 * 1000 / displayHz).length,
            metadata: data.metadata, skipped: data.skipped, powerBefore: before,
          });
          write(manifestName, manifest);
          console.log(`${label}: ${frames.length} frames, ${pacing.medianMs.toFixed(2)} ms median, ${pacing.p95Ms.toFixed(2)} ms p95`);
          break;
        } catch (error) {
          manifest.interrupted.push({ engine, index, attempt, reason: String(error), utc: new Date().toISOString() });
          write(manifestName, manifest);
          if (attempt === 2 || !/focus|visibility|interrupted|Power source/.test(String(error))) throw error;
          console.log(`${label} interrupted: ${error}`);
        }
      }
    }
  }
}

try {
  if (mode === "calibrate") {
    const name = scale === 1 ? "calibration-unscaled.png" : "calibration-scaled.png";
    const { seconds } = protocol.captures.find(pose => pose.id === protocol.calibration.pose);
    await inPage(async page => {
      await open(page, "three");
      await capture(page, seconds, null);
      await shot(page, name);
    });
  } else if (mode === "capture") {
    await captureImages();
  } else {
    await measure();
  }
} finally {
  await browser.close();
}
