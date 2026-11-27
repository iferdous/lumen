#!/usr/bin/env python3
"""Measure the Stage 1 renderer and verify Cornell floor colour bleeding."""
import argparse
from array import array
from datetime import datetime
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
from statistics import fmean, median
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
WIDTH, HEIGHT = 800, 600
SPP = 100
SEED = 42
BOUNCE_CAP = 3
FLOOR_CROPS = {
    "left": (119, 556, 156, 580),
    "right": (602, 550, 647, 579),
}
RENDER_ARGS = [
    "--scene", "cornell", "--width", str(WIDTH), "--height", str(HEIGHT),
    "--spp", str(SPP), "--seed", str(SEED), "--bounces", str(BOUNCE_CAP),
    "--integrator", "nee",
]


def command(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def power_snapshot():
    if sys.platform != "darwin":
        return {}
    return {
        "source": command("pmset", "-g", "batt").splitlines()[0],
        "settings": [
            line.strip()
            for line in command("pmset", "-g", "custom").splitlines()
            if line.startswith(("AC Power", "Battery Power")) or "lowpowermode" in line
        ],
        "load_average": os.getloadavg(),
    }


def render(binary, output, label, args, *extra):
    argv = [str(binary), *args, *extra, "--output", str(output / label)]
    completed = subprocess.run(argv, cwd=ROOT, text=True, capture_output=True, check=True)
    (output / f"{label}.log").write_text(completed.stderr)
    records = {
        key: value
        for line in completed.stderr.splitlines()
        if not line.startswith("output=")
        for key, value in (field.split("=", 1) for field in line.split())
    }
    print(f'{label}: {records["render_seconds"]} s render', flush=True)
    return records


def load_linear(path, width=WIDTH, height=HEIGHT):
    with path.open("rb") as image:
        assert image.readline() == b"PF\n"
        assert image.readline().split() == [str(width).encode(), str(height).encode()]
        assert image.readline() == b"-1.0\n"
        data = array("f")
        data.frombytes(image.read())
    if sys.byteorder == "big":
        data.byteswap()
    assert len(data) == width * height * 3, path
    return data


def pixels_in_crop(crop):
    x0, y0, x1, y1 = crop
    return [(x + (HEIGHT - 1 - y) * WIDTH) * 3 for y in range(y0, y1) for x in range(x0, x1)]


def verify_bleeding(output):
    beauty = load_linear(output / "cornell-linear.pfm")
    direct = load_linear(output / "cornell-direct-linear.pfm")
    normals = load_linear(output / "cornell-normals.pfm")
    results = {}
    for side, crop in FLOOR_CROPS.items():
        offsets = pixels_in_crop(crop)
        # Geometric +Y normal maps to this linear RGB in the normals view.
        floor = (0.5, 1.0, 0.5)
        assert all(
            abs(normals[offset + channel] - floor[channel]) < 1.0e-5
            for offset in offsets
            for channel in range(3)
        ), (side, crop)
        full = [fmean(beauty[i + c] for i in offsets) for c in range(3)]
        direct_only = [fmean(direct[i + c] for i in offsets) for c in range(3)]
        indirect = [fmean(beauty[i + c] - direct[i + c] for i in offsets) for c in range(3)]
        channel = 0 if side == "left" else 1
        other_channels = [value for index, value in enumerate(indirect) if index != channel]
        assert indirect[channel] > max(other_channels) > 0.0, (side, indirect)
        results[side] = {
            "xyxy_top_left_exclusive_end": crop,
            "pixel_count": len(offsets),
            "full_rgb": full,
            "direct_rgb": direct_only,
            "indirect_rgb": indirect,
        }
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--threads", type=int, default=os.cpu_count() or 1)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--output", type=Path, default=ROOT / "out" / "stage-1")
    parser.add_argument("--binary", type=Path, default=ROOT / "target" / "release" / "cpu")
    options = parser.parse_args()
    if options.threads < 2 or options.runs < 1:
        parser.error("--threads must be at least 2 and --runs must be positive")
    output = options.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    binary = options.binary.resolve()
    if os.name == "nt" and not binary.exists():
        binary = binary.with_suffix(".exe")
    source_commit = command("git", "rev-parse", "HEAD")
    source_dirty = bool(command("git", "status", "--porcelain"))
    benchmark_start = datetime.now().astimezone().isoformat()
    power_before = power_snapshot()

    draft_args = ["--width", "400", "--height", "300", "--spp", "16", "--seed", str(SEED)]
    render(binary, output, "cornell-draft.png", draft_args, "--threads", str(options.threads))

    groups = {"serial": [], "parallel": []}
    order = [("serial", 1), ("parallel", options.threads)]
    for trial in range(1, options.runs + 1):
        for label, threads in order if trial % 2 else reversed(order):
            name = f"cornell-{label}-{trial}.png"
            run = render(binary, output, name, RENDER_ARGS, "--threads", str(threads))
            groups[label].append({
                "trial": trial,
                "threads": threads,
                "file": name,
                "screen_sha256": sha256((output / name).read_bytes()).hexdigest(),
                "render_seconds": float(run["render_seconds"]),
                "encode_seconds": float(run["encode_seconds"]),
            })
    expected_image_hash = groups["serial"][0]["screen_sha256"]
    assert all(run["screen_sha256"] == expected_image_hash for runs in groups.values() for run in runs)
    power_after_timings = power_snapshot()

    threads = ("--threads", str(options.threads))
    counted = render(binary, output, "cornell-linear.pfm", RENDER_ARGS, *threads, "--count-rays")
    counts = {kind: int(counted[kind]) for kind in ("primary", "continuation", "visibility")}
    assert counts["primary"] == WIDTH * HEIGHT * SPP
    for filename, view in [
        ("cornell-direct-linear.pfm", "direct-only"),
        ("cornell-direct.png", "direct-only"),
        ("cornell-normals.pfm", "normals"),
        ("cornell-normals.png", "normals"),
        ("cornell-primitive-id.png", "primitive-id"),
    ]:
        render(binary, output, filename, RENDER_ARGS, *threads, "--view", view)
    crops = verify_bleeding(output)

    # The complete stdout trace is useful beside the render and its crops.
    trace = command(str(binary), *RENDER_ARGS, "--trace-pixel", "130", "570", "--sample", "0")
    (output / "cornell-floor-path.txt").write_text(trace + "\n")
    manifest = {
        "source_commit": source_commit,
        "source_dirty": source_dirty,
        "timestamp": benchmark_start,
        "host": {
            "architecture": platform.machine(),
            "platform": platform.system(),
            "version": platform.mac_ver()[0] if sys.platform == "darwin" else platform.release(),
            "os_build": command("sw_vers", "-buildVersion") if sys.platform == "darwin" else None,
            "cpu": command("sysctl", "-n", "machdep.cpu.brand_string") if sys.platform == "darwin" else platform.processor(),
            "logical_cpus": os.cpu_count(),
            "memory_bytes": int(command("sysctl", "-n", "hw.memsize")) if sys.platform == "darwin" else None,
            "power_before": power_before,
            "power_after_timings": power_after_timings,
            "rustc": command("rustc", "--version", "--verbose"),
        },
        "workload": {
            "scene": "cornell",
            "triangles": 36,
            "width": WIDTH,
            "height": HEIGHT,
            "spp": SPP,
            "seed": SEED,
            "bounce_cap": BOUNCE_CAP,
            "integrator": "nee",
            "profile": "release",
            "timing": "render allocation through finite-image validation, excluding setup and encode",
            "ray_counters_in_timed_runs": False,
        },
        "preview_sha256": expected_image_hash,
        "runs": groups,
        "median_render_seconds": {
            label: median(run["render_seconds"] for run in runs) for label, runs in groups.items()
        },
        "counted_run": {
            "threads": options.threads,
            "render_seconds": float(counted["render_seconds"]),
            "rays": counts,
            "all_queries_per_second": sum(counts.values()) / float(counted["render_seconds"]),
        },
        "linear_floor_crops": crops,
    }
    report = output / "stage-1-benchmarks.json"
    report.write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"Verified matching PNG hashes and both floor crops. Report: {report}", flush=True)


if __name__ == "__main__":
    main()
