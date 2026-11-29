#!/usr/bin/env python3
"""Replay and verify the fixed-resolution Stage 4 native motion benchmark."""
import argparse
from datetime import datetime
from hashlib import sha256
import json
from pathlib import Path
import platform
from statistics import median
import subprocess
import sys
import time

from stage1 import ROOT, command, power_snapshot

PROFILES = (
    ("cornell-800", "cornell", 800, 600, 1000 / 60),
    ("sponza-800", "sponza", 800, 600, 1000 / 30),
    ("sponza-1280", "sponza", 1280, 720, 1000 / 30),
)
WARMUP_SECONDS = 10
MEASUREMENT_SECONDS = 60
PATH = ROOT / "benchmarks" / "paths" / "native-v1.json"


def sha(path):
    with path.open("rb") as source:
        return sha256(source.read()).hexdigest()


def write(path, contents):
    path.write_text(json.dumps(contents, indent=2, allow_nan=False) + "\n")


def trial(output, profile, index, camera_path, attempt=1, keep_visible=False, offscreen=False):
    label, scene, width, height, _ = profile
    name = trial_name(label, index, attempt)
    log = output / f"{name}.log"
    report = output / f"{name}.json"
    argv = [
        str(ROOT / "target/release/gpu-live"),
        "--scene", scene, "--width", str(width), "--height", str(height),
        "--bounces", "3", "--seed", "42", "--workgroup", "8", "--benchmark", str(report),
        "--warmup", str(WARMUP_SECONDS), "--seconds", str(MEASUREMENT_SECONDS),
    ]
    if keep_visible:
        argv.append("--keep-visible")
        # Let the previous native window leave the desktop before creating a new one.
        time.sleep(3)
    if offscreen:
        argv.append("--offscreen")
    print(f"{name}, {WARMUP_SECONDS} s warm-up and {MEASUREMENT_SECONDS} s motion", flush=True)
    before = power_snapshot()
    with log.open("w") as stream:
        result = subprocess.run(
            argv, cwd=ROOT, stdout=stream, stderr=subprocess.STDOUT, check=False,
            timeout=WARMUP_SECONDS + MEASUREMENT_SECONDS + 45,
        )
    if result.returncode:
        last = log.read_text().splitlines()
        raise RuntimeError(f"{label} exited {result.returncode}. {last[-1] if last else 'Empty log'}. See {log}")
    raw = json.loads(report.read_text())
    expected = {
        "scene": scene, "internal_extent": [width, height], "spp_per_moving_frame": 1,
        "bounce_cap": 3, "profile": "release", "warmup_seconds": WARMUP_SECONDS,
        "measurement_seconds": MEASUREMENT_SECONDS, "camera_path": camera_path,
        "max_frames_in_flight": 2,
    }
    if offscreen:
        expected.update(target_extent=[width, height], timing_boundary="queue-submit-offscreen",
                        frame_columns=["submit_return_elapsed_ms", "gpu_compute_ms"])
    for name, value in expected.items():
        if raw[name] != value:
            raise RuntimeError(f"{report}: {name} was {raw[name]}, expected {value}")
    frames = raw.pop("frames")
    skipped = raw.pop("skipped")
    intervals = [r[0] - l[0] for l, r in zip(frames, frames[1:])]
    if len(frames) != raw["frame_count"] or any(interval <= 0 for interval in intervals):
        raise RuntimeError(f"{report}: frame timestamps are missing or out of order")
    if abs(median(intervals) - raw["median_ms"]) > 1e-8:
        raise RuntimeError(f"{report}: inconsistent median")
    raw["window_interrupted"] = (
        frames[-1][0] < (MEASUREMENT_SECONDS - 1) * 1000
        or any(t >= WARMUP_SECONDS and reason in ("window hidden", "occluded")
               for t, reason in skipped)
    )
    refresh = raw.get("display_refresh_millihertz")
    period = 1e6 / refresh if refresh else None
    raw["near_refresh_period"] = period is not None and abs(raw["median_ms"] / period - 1) < 0.02
    raw["skipped_acquisitions"] = skipped
    raw["raw_file"] = report.name
    raw["raw_sha256"] = sha(report)
    raw["command"] = argv
    raw["power_before"] = before
    raw["power_after"] = power_snapshot()
    del raw["camera_path"]
    print(log.read_text().splitlines()[-1], flush=True)
    return raw


def trial_name(label, index, attempt):
    base = f"{label}-{index}"
    return base if attempt == 1 else f"{base}-retry-{attempt - 1}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--output", type=Path, default=ROOT / "out/stage-4/measured")
    parser.add_argument("--profile", action="append", choices=[p[0] for p in PROFILES],
                        help="Select a workload. Repeat to select more than one.")
    parser.add_argument("--keep-visible", action="store_true",
                        help="Keep each benchmark window above ordinary desktop windows.")
    parser.add_argument("--offscreen", action="store_true",
                        help="Measure rendering to a texture without creating a desktop window.")
    parser.add_argument("--resume", action="store_true",
                        help="Continue valid trials of the same executable source revision.")
    args = parser.parse_args()
    if args.runs <= 0:
        parser.error("--runs must be positive")
    if args.offscreen and args.keep_visible:
        parser.error("Choose either offscreen or keep-visible.")
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    profiles = tuple(p for p in PROFILES if not args.profile or p[0] in args.profile)
    asset = json.loads((ROOT / "assets/crytek-sponza.json").read_text())
    for filename, expected in asset["files"].items():
        path = ROOT / "assets/raw/crytek_sponza" / filename
        if not path.is_file() or sha(path) != expected:
            parser.error(f"Missing or mismatched Sponza asset {path}. Run scripts/fetch_sponza.py.")
    scene_path = json.loads(PATH.read_text())
    results = {
        "source_commit": command("git", "rev-parse", "HEAD"),
        "source_dirty": bool(command("git", "status", "--porcelain", "--untracked-files=no", "--",
                                     "src", "shaders", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml",
                                     "benchmarks/stage4.py", "benchmarks/paths/native-v1.json")),
        "render_mode": "offscreen" if args.offscreen else "window",
        "timestamp": datetime.now().astimezone().isoformat(),
        "path_file": str(PATH.relative_to(ROOT)),
        "path_sha256": sha(PATH),
        "path": scene_path,
        "host": {
            "architecture": platform.machine(),
            "platform": platform.system(),
            "platform_version": platform.mac_ver()[0] if sys.platform == "darwin" else platform.release(),
            "rustc": command("rustc", "--version", "--verbose"),
        },
        "sponza_asset_id": asset["asset_id"],
        "sponza_asset_sha256": asset["files"],
        "workloads": {
            p[0]: {"target_median_ms": p[-1], "trials": [], "interrupted_attempts": []}
            for p in profiles
        },
    }
    if sys.platform == "darwin":
        results["host"].update({
            "model": command("sysctl", "-n", "hw.model"),
            "os_build": command("sw_vers", "-buildVersion"),
            "cpu": command("sysctl", "-n", "machdep.cpu.brand_string"),
            "memory_bytes": int(command("sysctl", "-n", "hw.memsize")),
        })
    report = output / "stage-4-benchmarks.json"
    if args.resume:
        if not report.is_file():
            parser.error("No existing benchmark manifest to resume.")
        previous = json.loads(report.read_text())
        renderer_changes = command(
            "git", "diff", "--name-only", previous["source_commit"], "--",
            "src", "shaders", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml",
        )
        if renderer_changes:
            parser.error("Resume requires the saved executable's renderer source.")
        for key in ("path_sha256", "sponza_asset_sha256"):
            if previous[key] != results[key]:
                parser.error(f"The saved run has a different {key}.")
        if not set(results["workloads"]).issubset(previous["workloads"]):
            parser.error("The saved run has a different profile set.")
        if previous.get("render_mode", "window") != results["render_mode"]:
            parser.error("The saved run uses a different render target mode.")
        results = previous
    for i in range(args.runs):
        # Rotate the order to put each profile first once in three rounds.
        start = i % len(profiles)
        for profile in profiles[start:] + profiles[:start]:
            summary = results["workloads"][profile[0]]
            trials = summary["trials"]
            if len(trials) > i:
                continue
            attempt = 1
            while (output / f"{trial_name(profile[0], i + 1, attempt)}.log").exists():
                attempt += 1
            for number in (attempt, attempt + 1):
                try:
                    run = trial(output, profile, i + 1, scene_path, attempt=number,
                                keep_visible=args.keep_visible, offscreen=args.offscreen)
                except RuntimeError as error:
                    summary.setdefault("run_errors", []).append({
                        "log": f"{trial_name(profile[0], i + 1, number)}.log",
                        "reason": str(error),
                    })
                    write(report, results)
                    if number != attempt or "fewer than two measured frames" not in str(error):
                        raise
                    print("No visible measured frames. Repeating once.", flush=True)
                else:
                    if not run["window_interrupted"]:
                        break
                    summary["interrupted_attempts"].append(run)
                    write(report, results)
                    if number != attempt:
                        raise RuntimeError("Window visibility changed again. Resume once the desktop is available.")
                    print("Window visibility changed during measurement. Repeating once.", flush=True)
            trials.append(run)
            times = [entry["median_ms"] for entry in trials]
            summary["median_of_medians_ms"] = median(times)
            summary["fps_from_median"] = 1000 / summary["median_of_medians_ms"]
            summary["run_median_range_ms"] = [min(times), max(times)]
            if not args.offscreen:
                summary["meets_target_median"] = summary["median_of_medians_ms"] <= summary["target_median_ms"]
            write(report, results)
    print(f"Report saved to {report}", flush=True)


if __name__ == "__main__":
    main()
