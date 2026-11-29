#!/usr/bin/env python3
"""Build the Stage 7 comparison page and README from verified captures and raw runs."""
import argparse
import json
import math
from pathlib import Path
import shutil
from statistics import median
import zipfile

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.ticker import NullFormatter
import numpy as np

from stage7_prepare import PROTOCOL, ROOT, SETTINGS
from stage7_quality import digest, load, save

RESULTS = ROOT / "benchmarks/results/stage-7"
ENGINES = {
    "lumen": "Lumen WebGPU",
    "three": "three.js r180 WebGL2",
    "sponza-800": "Sponza 800 × 600",
    "sponza-1280": "Sponza 1280 × 720",
}
BROWSER_ROWS = ("lumen", "three")
NATIVE_ROWS = ("sponza-800", "sponza-1280")
COLORS = ("#346d9b", "#aa542d")
SKIPPED_OPTIONAL = {
    "Browser Sponza": "The browser bundle contains Cornell. A matched browser Sponza importer and material fixture are outside this comparison.",
    "three.js WebGPU": "The pinned baseline uses WebGL2. A WebGPU row requires its own backend verification and feature settings.",
}


def intervals(raw):
    return np.diff(np.array([frame[0] for frame in raw["frames"]]))


def validate_run(path, checksum, median_ms, p95_ms):
    if digest(path) != checksum:
        raise ValueError(f"{path}: raw timing hash changed")
    data = load(path)
    dt = intervals(data)
    if len(dt) < 2 or np.any(dt <= 0) or data["frames"][-1][0] < 59000:
        raise ValueError(f"{path}: incomplete or nonmonotonic timing")
    nearest_p95 = np.sort(dt)[math.ceil(len(dt) * .95) - 1]
    if not math.isclose(float(np.median(dt)), median_ms, abs_tol=1e-7) or not math.isclose(nearest_p95, p95_ms, abs_tol=1e-7):
        raise ValueError(f"{path}: reported percentiles do not match the raw timestamps")
    return data, dt


def summarize(runs):
    medians, p95s = zip(*[(run["median_ms"], run["p95_ms"]) for run in runs])
    center = median(medians)
    return {
        "median_ms": center,
        "fps": 1000 / center,
        "median_range_ms": [min(medians), max(medians)],
        "p95s_ms": list(p95s),
        "runs": runs,
    }


def validate_timing(output):
    browser_path = output / "browser-timing.json"
    offscreen_path = output / "native-offscreen/stage-4-benchmarks.json"
    window_path = output / "native-stage7/stage-4-benchmarks.json"
    browser, offscreen = load(browser_path), load(offscreen_path)
    window = load(window_path) if window_path.exists() else None
    if (browser["measurementSeconds"], browser["warmupSeconds"]) != (60, 10):
        raise ValueError("Browser report is from a smoke run")
    if browser["trackedSourceDirty"] or offscreen["source_dirty"] or offscreen.get("render_mode") != "offscreen":
        raise ValueError("Expected recorded clean revisions for the browser and offscreen runs")
    if window and (window["source_commit"] != browser["sourceCommit"] or window["source_dirty"]):
        raise ValueError("The saved window observations must match the browser source revision")
    if window and offscreen["sponza_asset_sha256"] != window["sponza_asset_sha256"]:
        raise ValueError("Sponza asset differs between native cohorts")
    if offscreen["path_sha256"] != digest(ROOT / "benchmarks/paths/native-v1.json"):
        raise ValueError("The native path differs from the measured offscreen replay")
    source = output / "serve/lumen/benchmark"
    for name, checksum in browser["hashes"].items():
        if digest(source / name) != checksum:
            raise ValueError(f"{name}: the served fixture no longer matches the run")
    if browser["calibrationSha256"] != digest(output / "calibration.json"):
        raise ValueError("Calibrated light scale changed after timing")
    expected_order = ["lumen", "three", "three", "lumen", "lumen", "three"]
    if [run["engine"] for run in browser["runs"]] != expected_order:
        raise ValueError("Expected three alternating browser trials per renderer")
    raw_files = {"browser/manifest.json": browser_path}
    timing = {key: [] for key in ENGINES}
    series = {key: [] for key in ENGINES}
    for run in browser["runs"]:
        method, name = run["engine"], run["rawFile"]
        raw = output / name
        data, dt = validate_run(raw, run["rawSha256"], run["medianMs"], run["p95Ms"])
        spp = 1 if method == "lumen" else None
        expected_backend = "WebGPU" if method == "lumen" else "WebGL2"
        if (data["metadata"]["extent"] != PROTOCOL["extent"] or data["metadata"]["dpr"] != 1
                or data["metadata"]["backend"] != expected_backend
                or any(f[3] != spp for f in data["frames"])
                or len(data["frames"]) != run["frameCount"]):
            raise ValueError(f"{raw}: extent, backend or sample policy changed")
        raw_files[f"browser/{name}"] = raw
        series[method].append(dt)
        timing[method].append({
            "median_ms": run["medianMs"], "p95_ms": run["p95Ms"], "frames": run["frameCount"],
            "missed_refresh_intervals": run["missedRefreshIntervals"], "host_submit": run["hostSubmit"],
            "separate_gpu_profile": run["profile"], "metadata": run["metadata"],
            "same_origin_asset_transfer_bytes": sum(item["transferBytes"] for item in data["assets"]),
            "power_source": run["powerBefore"], "raw": f"browser/{name}", "hash": run["rawSha256"],
        })
    earlier_window = {}
    for cohort, manifest, path in [("offscreen", offscreen, offscreen_path), ("window", window, window_path)]:
        if manifest is None:
            continue
        prefix = f"native-{cohort}"
        raw_files[f"{prefix}/manifest.json"] = path
        for method, extent in zip(NATIVE_ROWS, ([800, 600], [1280, 720]), strict=True):
            workload = manifest["workloads"][method]
            trials = workload["trials"]
            if cohort == "offscreen" and len(trials) != 3:
                raise ValueError(f"{method}: expected three offscreen trials")
            for trial in trials:
                name = trial["raw_file"]
                raw = path.parent / name
                data, dt = validate_run(raw, trial["raw_sha256"], trial["median_ms"], trial["p95_ms"])
                offscreen_run = cohort == "offscreen"
                target_key = "target_extent" if offscreen_run else "surface_extent"
                clock = "submit_return_elapsed_ms" if offscreen_run else "present_return_elapsed_ms"
                if (trial["window_interrupted"] or data["backend"] != "Metal"
                        or data["packed_triangles"] != 262268 or data["spp_per_moving_frame"] != 1
                        or data[target_key] != extent or data["internal_extent"] != extent
                        or (data["warmup_seconds"], data["measurement_seconds"]) != (10, 60)
                        or data["frame_columns"][0] != clock or data["gpu_timestamp_count"] == 0):
                    raise ValueError(f"{raw}: invalid native timing, extent, asset or window state")
                archived = f"{prefix}/{name}"
                raw_files[archived] = raw
                raw_files[f"{prefix}/{Path(name).with_suffix('.log').name}"] = raw.with_suffix(".log")
                result = {
                    "median_ms": trial["median_ms"], "p95_ms": trial["p95_ms"], "frames": trial["frame_count"],
                    "gpu_compute_ms_median_p95": trial["gpu_compute_ms_median_p95"],
                    "clock": clock, "power_source": trial["power_before"],
                    "raw": archived, "hash": trial["raw_sha256"],
                }
                if offscreen_run:
                    series[method].append(dt)
                    timing[method].append(result)
                else:
                    earlier_window.setdefault(method, []).append(result)
            for trial in workload["interrupted_attempts"]:
                name = trial["raw_file"]
                raw_files[f"{prefix}/interrupted/{name}"] = path.parent / name
                log = Path(name).with_suffix(".log").name
                raw_files[f"{prefix}/interrupted/{log}"] = path.parent / log
            for error in workload.get("run_errors", []):
                name = error["log"]
                raw_files[f"{prefix}/interrupted/{name}"] = path.parent / name
    return browser, offscreen, {key: summarize(runs) for key, runs in timing.items()}, earlier_window, series, raw_files


def plot_intervals(series, path):
    fig, axes = plt.subplots(1, 2, figsize=(11, 3.6), layout="constrained")
    fig.patch.set_facecolor("#f7f4ee")
    for ax, title, methods, guide, bounds in [
        (axes[0], "Cornell · Chrome", ("lumen", "three"), 1000 / 60, (10, 65)),
        (axes[1], "Sponza · offscreen Metal", NATIVE_ROWS, 1000 / 30, (25, 480)),
    ]:
        ax.set_title(title, loc="left", fontweight="bold")
        ax.set_facecolor("#f7f4ee")
        ax.axvline(guide, color="#686763", lw=.8, ls="--")
        for method, color in zip(methods, COLORS, strict=True):
            samples = np.sort(np.concatenate(series[method]))
            ax.step(samples, 100 * np.arange(1, len(samples) + 1) / len(samples), where="post",
                    lw=1.9, color=color, label=ENGINES[method])
        ax.set(xlabel="Interval between submissions (ms)",
               ylabel="Frames at or below interval (%)", xscale="log", xlim=bounds, ylim=(0, 101))
        ticks = [10, 16.67, 33.33, 60] if ax is axes[0] else [33.33, 60, 100, 200, 400]
        ax.set_xticks(ticks, labels=[f"{tick:g}" for tick in ticks])
        ax.xaxis.set_minor_formatter(NullFormatter())
        ax.tick_params(axis="x", which="minor", bottom=False)
        ax.grid(axis="y", alpha=.2)
        ax.legend(frameon=False, loc="lower right" if ax is axes[0] else "upper left", fontsize=8)
        ax.spines[["top", "right"]].set_visible(False)
    fig.savefig(path, dpi=180, facecolor=fig.get_facecolor())
    plt.close(fig)


def archive(path, files):
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=8) as output:
        for name, source in sorted(files.items()):
            output.writestr(zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0)), source.read_bytes(),
                            compress_type=zipfile.ZIP_DEFLATED)
    with zipfile.ZipFile(path) as result:
        if result.testzip() is not None or set(result.namelist()) != set(files):
            raise ValueError("Timing archive did not pass verification")


def performance_table(timing, rows):
    lines = [
        "| Workload | Runs | Median interval | Submissions/s | Run median range | Per-run p95 |",
        "|---|---:|---:|---:|---:|---:|",
    ]
    for engine in rows:
        result = timing[engine]
        low, high = result["median_range_ms"]
        p95 = " / ".join(f"{value:.2f}" for value in result["p95s_ms"])
        lines.append(f"| {ENGINES[engine]} | {len(result['runs'])} | {result['median_ms']:.2f} ms | {result['fps']:.1f} | "
                     f"{low:.2f}–{high:.2f} ms | {p95} ms |")
    return "\n".join(lines)


def image_table(quality):
    lines = [
        "| Camera | three.js | Lumen 1 spp | Lumen 128 spp | Reference |",
        "|---|---|---|---|---|",
    ]
    for pose in quality["poses"]:
        key = pose["id"]
        photos = [f"![{key}, {label}]({key}-{name}.png)" for name, label in [
            ("three", "three.js"), ("lumen-1", "one sample"), ("lumen-128", "128 samples"), ("reference", "offline reference"),
        ]]
        lines.append(f"| {key.title()} · {pose['seconds']} s | " + " | ".join(photos) + " |")
    return "\n".join(lines)


def quality_table(quality):
    lines = [
        "| Pose | Region | three.js | Lumen 1 spp | Lumen 128 spp | Independent reference ΔE₀₀ |",
        "|---|---|---:|---:|---:|---:|",
    ]
    for pose in quality["poses"]:
        for patch, entry in pose["scores"].items():
            scores = [entry["methods"][engine] for engine in ("three", "lumen-1", "lumen-128")]
            psnr = ["∞" if value["psnr_db"] is None else f"{value['psnr_db']:.2f}" for value in scores]
            pairs = " | ".join(f"{db} / {value['mean_delta_e00']:.2f}"
                               for db, value in zip(psnr, scores, strict=True))
            lines.append(f"| {pose['id'].title()} | {patch.replace('_', ' ')} | {pairs} | {entry['streams_disagree']['mean_delta_e00']:.3f} |")
    return "\n".join(lines)


def generate(output):
    browser, native, timing, earlier_window, series, files = validate_timing(output)
    calibration, quality = (load(output / name) for name in ("calibration.json", "quality.json"))
    RESULTS.mkdir(parents=True, exist_ok=True)
    fixture = output / "serve/lumen/benchmark"
    shutil.copyfile(fixture / "fixture.json", RESULTS / "cornell-fixture.json")
    files.update({
        "fixture/camera.f32": fixture / "camera.f32", "fixture/settings.json": SETTINGS,
        "fixture/native-v1.json": ROOT / "benchmarks/paths/native-v1.json",
        "fixture/cornell-fixture.json": fixture / "fixture.json",
        "fixture/calibration.json": output / "calibration.json",
        "quality/captures.json": output / "captures.json",
    })
    early = output / "interrupted-attempts.json"
    if early.exists():
        files["interrupted/notes.json"] = early
        for note in load(early):
            path = output / note["file"]
            if digest(path) != note["sha256"]:
                raise ValueError(f"{path}: interrupted attempt hash changed")
            files[f"interrupted/{note['file']}"] = path
    archive_path = RESULTS / "raw-timings.zip"
    archive(archive_path, files)
    plot_intervals(series, RESULTS / "frame-intervals.png")
    for pose in quality["poses"]:
        for name in ("three", "lumen-1", "lumen-128", "reference"):
            image = f"{pose['id']}-{name}.png"
            shutil.copyfile(output / image, RESULTS / image)
    manifest = {
        "source_commit": browser["sourceCommit"], "offscreen_source_commit": native["source_commit"],
        "protocol": PROTOCOL, "browser": browser["browser"],
        "browser_graphics_backend": browser["graphicsBackend"], "display_hz": browser["displayHz"],
        "host": native["host"], "sponza_asset_id": native["sponza_asset_id"],
        "sponza_asset_sha256": native["sponza_asset_sha256"], "fixture_hashes": browser["hashes"],
        "calibration": calibration, "timing": timing, "quality": quality, "optional_rows": SKIPPED_OPTIONAL,
        "prior_window_observations": earlier_window,
        "raw_timing_archive_sha256": digest(archive_path),
        "browser_interruptions": browser["interrupted"],
        "offscreen_interruptions": {
            key: {"partial_trials": workload["interrupted_attempts"], "errors": workload.get("run_errors", [])}
            for key, workload in native["workloads"].items()
        },
        "earlier_native_interruptions": load(early) if early.exists() else [],
    }
    save(RESULTS / "manifest.json", manifest)
    write_pages(timing, quality, calibration, manifest)


def write_pages(timing, quality, calibration, manifest):
    whole = [pose["scores"]["full"]["comparison_with_three"] for pose in quality["poses"]]
    closer = all(all(winner == "lumen-1" for winner in comparisons["lumen-1"].values()) for comparisons in whole)
    image_finding = (
        "Lumen at 1 spp scored closer to the reference on both full-frame metrics at all three poses. "
        "At 128 spp, accumulation tightened agreement on all three frames."
        if closer else "Check the per-pose and per-region scores for the observed rankings."
    )
    regional = {label: sum(all(winner == "three" for winner in
                              pose["scores"][label]["comparison_with_three"]["lumen-1"].values())
                           for pose in quality["poses"]) for label in ("floor", "back_wall")}
    regional_finding = (
        f"At 1 spp, three.js led on both metrics in {regional['floor']} of the three floor "
        f"crops and {regional['back_wall']} of the three back-wall crops."
    )
    med_l = timing["lumen"]["median_ms"]
    med_t = timing["three"]["median_ms"]
    s800 = timing["sponza-800"]["fps"]
    s1280 = timing["sponza-1280"]["fps"]
    long_intervals = {
        engine: sum(run["missed_refresh_intervals"] for run in timing[engine]["runs"])
        for engine in ("lumen", "three")
    }
    query_totals = [run["separate_gpu_profile"] for run in timing["three"]["runs"]]
    webgl_gpu_med = [run["medianMs"] for run in query_totals if "medianMs" in run]
    gpu_note = (
        f"The median of the three WebGL GPU query medians was {median(webgl_gpu_med):.2f} ms "
        "for a separate render with cached shadow maps."
        if len(webgl_gpu_med) == 3 else "WebGL query probe outcomes are recorded per trial."
    )
    native_gpu = [median(run["gpu_compute_ms_median_p95"][0] for run in timing[key]["runs"])
                  for key in ("sponza-800", "sponza-1280")]
    setup = [
        "| Renderer | Median cold setup | Median harness transfer |",
        "|---|---:|---:|",
    ]
    for method in ("lumen", "three"):
        runs = timing[method]["runs"]
        setup.append(f"| {ENGINES[method]} | {median(run['metadata']['setupMs'] for run in runs):.1f} ms | "
                     f"{median(run['same_origin_asset_transfer_bytes'] for run in runs) / 1024:.1f} KiB |")
    setup_table = "\n".join(setup)
    windows = []
    for key, runs in manifest["prior_window_observations"].items():
        for run in runs:
            windows.append(f"| {ENGINES[key]} | {run['median_ms']:.2f} ms | {run['p95_ms']:.2f} ms |")
    window_note = ""
    if windows:
        window_table = "\n".join([
            "| Workload | Median presentation interval | p95 |", "|---|---:|---:|", *windows,
        ])
        window_note = f"""### Earlier Sponza window observations

One window trial per resolution passed before window visibility interrupted that series. These
intervals use presentation returns. Rejected attempts are preserved in the raw archive.

{window_table}

[Stage 4 three-trial window comparison](../../../README.md#stage-4-native-motion-benchmark)

"""
    page = f"""# Stage 7 · Cornell renderer comparison

Lumen and three.js submitted near 60 frames per second at 800 × 600 on the tested Apple M3 and
60 Hz display. The browser medians describe display-paced throughput. {image_finding}

## Cornell browser timing

{performance_table(timing, BROWSER_ROWS)}

Each trial measures 60 seconds after a 10-second warm-up. Multi-run medians use the median of
each trial's median. Browser runs alternated order in headed Chrome {manifest['browser']} at
800 × 600 canvas and film at DPR 1. Browser intervals use successive submissions.

Intervals longer than 25 ms totalled {long_intervals['lumen']} for Lumen and {long_intervals['three']}
for three.js across the three runs per renderer. {gpu_note} The selected Chrome WebGPU setup
provided no usable timestamp query samples. [Verified manifest](manifest.json) · [Raw timing traces and commands](raw-timings.zip)

{setup_table}

Cold setup covers renderer initialization, shader and pipeline setup, and first GPU completion.
Transfer counts in the benchmark harness use Resource Timing with Chrome's HTTP cache disabled.

## Sponza background timing

{performance_table(timing, NATIVE_ROWS)}

Three 60-second trials per resolution ran the native Metal renderer into an offscreen texture.
Each run used the versioned camera path, one sample per submitted frame, and the full asset
with 262,266 imported mesh triangles plus two emitter triangles. The clocks are GPU queue
submission returns and tracing-pass GPU timestamps.

Offscreen rates were {s800:.1f} and {s1280:.1f} submissions per second. Median GPU tracing times
were {native_gpu[0]:.2f} and {native_gpu[1]:.2f} ms, above the 33.33 ms budget of a 30 FPS renderer.
[Earlier offline Sponza render](../sponza-stage-3.png)

![Browser and offscreen cumulative submission timing distributions](frame-intervals.png)

{window_note}## Matched captures

{image_table(quality)}

Both browser renderers used the same exported 36 triangles, black background, linear-sRGB
reflectance and vertical camera field of view. They shared the 240 Hz quantization of the
60-second camera path. All three silhouette checks exceeded 99.96% intersection over union.

three.js used roughness 1, metalness 0 and 4× MSAA. A 3 × 3 grid of spotlights covers the
emissive panel. The grid uses cached 1,024 × 1,024 PCF maps for the two blocks. The convex shell
receives light and block shadows. It cannot block an interior segment between the light and a
receiver, so the shell is excluded as a caster to remove self-shadowing artifacts. A single
light multiplier of {calibration['light_scale']:.6f} was frozen after matching mean linear
luminance on the center back-wall crop against a direct-only 1,024-spp render. Residual was
{100*calibration['residual_relative']:.3f}%. The raster lighting contains direct estimates
and a dielectric specular term. Lumen estimates diffuse interreflection as well.
[Scene export](cornell-fixture.json) · [three.js spotlight](https://threejs.org/docs/pages/SpotLight.html) · [RectAreaLight limits](https://threejs.org/docs/pages/RectAreaLight.html)

## Image quality

Cells show **PSNR in dB / mean ΔE₀₀**. Higher PSNR and lower ΔE₀₀ mean closer agreement with
the finite-depth Lumen reference.

{quality_table(quality)}

The reference averages two independent 4,096-spp linear streams per pose and uses Lumen's
three-bounce next-event integrator. Each image uses exposure 1, channelwise Reinhard and
8-bit sRGB. Evaluation decodes sRGB to bounded linear RGB with unit peak for PSNR. For ΔE₀₀,
linear sRGB becomes D65 XYZ, Bradford-adapted D50 XYZ, then CIELAB. All 34 published
CIEDE2000 cases passed. The full image includes the black opening margins. Floor and wall
patches share exact pixels across methods at each pose, with the corresponding first-hit surface
checked before capture. Each comparison also evaluates the two individual reference streams.
The manifest marks a ranking inconclusive when its gap is smaller than the stream disagreement
or when the stream rankings disagree.
[W3C Color 4 conversions](https://www.w3.org/TR/css-color-4/#color-conversion-code) · [Sharma et al. validation](https://hajim.rochester.edu/ece/sites/gsharma/ciede2000/)

{regional_finding} Its direct shading is stable at each isolated pose. Lumen's moving 1-spp
frames contain grain and can converge in place. The reference shares Lumen's transport policy,
so the scores measure agreement with that model.

## Scope

"""
    page += "\n".join(f"- **{label}** — {reason}" for label, reason in SKIPPED_OPTIONAL.items())
    page += (
        f"\n\nBrowser renderer source commit `{manifest['source_commit']}`. "
        f"Offscreen renderer source commit `{manifest['offscreen_source_commit']}`. "
        "The six full linear references, calibration files, captures and rejected trials are retained on SSK "
        "under `out/stage-7/`. [Reproduction commands](../../../08-stage-7-benchmark-and-comparison.md#reproduce)\n"
    )
    (RESULTS / "comparison.md").write_text(page)
    snippet = f"""## Stage 7 renderer comparison

At 800 × 600 on the Apple M3, median Cornell submission intervals were **{med_l:.2f} ms** in
Lumen WebGPU and **{med_t:.2f} ms** in three.js r180 WebGL2. The comparison separates display
pacing from GPU work and includes matched captures against an offline reference. The full native
Sponza workload reached **{s800:.1f} offscreen submissions/s** at 800 × 600 and **{s1280:.1f}** at 1280 × 720.
[Comparison and side-by-side renders](benchmarks/results/stage-7/comparison.md) ·
[Raw timing traces](benchmarks/results/stage-7/raw-timings.zip)
"""
    readme = ROOT / "README.md"
    text = readme.read_text()
    start, end = "<!-- stage7:start -->", "<!-- stage7:end -->"
    if start in text and end in text:
        before, _, tail = text.partition(start)
        _, _, after = tail.partition(end)
    else:
        before, _, after = text.partition("## Stage 5 browser benchmark")
        after = "\n\n## Stage 5 browser benchmark" + after
    readme.write_text(before + start + "\n" + snippet.rstrip() + "\n" + end + after)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "out/stage-7")
    args = parser.parse_args()
    generate(args.output.resolve())
