#!/usr/bin/env python3
"""Validate native GPU transport against the CPU reference and time Sponza."""
import argparse
from datetime import datetime
from hashlib import sha256
import json
from math import isfinite, sqrt
import os
from pathlib import Path
import platform
import re
from statistics import median
import subprocess
import sys

from stage1 import ROOT, command, load_linear, power_snapshot

CORNELL = (400, 300, 64)
SPONZA_CHECK = (400, 300, 32)
WORKGROUP_SWEEP = (800, 600, 24)
SPONZA_FULL = (1920, 1080, 100)
SEED_PAIRS = ((42, 43), (103, 104), (207, 208))
CROPS = {
    "image": (0, 0, 400, 300),
    "floor_left": (60, 278, 78, 290),
    "floor_right": (301, 275, 323, 289),
    "wall": (26, 70, 78, 130),
    "shadow": (55, 284, 70, 295),
}
TOLERANCE = 2e-5
EDGE_THRESHOLD = 1e-3
DISPATCH_SPP = 4
TRIALS = 3


def file_hash(path):
    with path.open("rb") as source:
        return sha256(source.read()).hexdigest()


def native_run(output, label, argv):
    run = subprocess.run(argv, cwd=ROOT, check=False, text=True, capture_output=True)
    log = output / f"{label}.log"
    log.write_text(run.stdout + run.stderr)
    if run.returncode:
        raise RuntimeError(f"{label} failed with exit code {run.returncode}. See {log}.")
    return run.stderr


def render(output, binary, label, scene, workload, seed, threads, *,
           group=8, view="beauty", png=False, linear=True):
    width, height, spp = workload
    png_path = output / f"{label}.png"
    pfm_path = output / f"{label}.pfm"
    argv = [
        str(ROOT / "target" / "release" / binary), "--scene", scene, "--width", str(width),
        "--height", str(height), "--spp", str(spp), "--seed", str(seed), "--bounces", "3",
        "--integrator", "nee", "--view", view, "--output", str(png_path if png else pfm_path),
    ]
    if binary == "cpu":
        argv += ["--threads", str(threads), "--traversal", "sah" if scene == "sponza" else "brute-force"]
    else:
        argv += ["--bvh", "sah", "--workgroup", str(group), "--samples-per-dispatch", str(DISPATCH_SPP)]
        if png and linear:
            argv += ["--linear-output", str(pfm_path)]
    log = native_run(output, label, argv)
    timings = {
        key: None if value == "unavailable" else float(value)
        for key, value in re.findall(r"([a-z_]+_seconds)=(unavailable|[0-9.]+)", log)
    }
    print(f'{label}  {timings["render_seconds"]:.4f} s render', flush=True)
    artifacts = ([png_path] if png else []) + ([pfm_path] if linear else [])
    return {
        "label": label,
        "timings": timings,
        "sha256": {path.name: file_hash(path) for path in artifacts},
        "configuration_log": [
            line for line in log.splitlines()
            if line.startswith(("scene=", "buffer_bytes=", "import="))
        ],
    }


def linear_image(output, label, workload):
    data = load_linear(output / f"{label}.pfm", *workload[:2])
    if not all(map(isfinite, data)):
        raise ValueError(f"Non-finite linear colour in {label}")
    return data


def region_offsets(crop, width, height):
    x0, y0, x1, y1 = crop
    return [
        3 * (width * (height - 1 - y) + x)
        for y in range(y0, y1) for x in range(x0, x1)
    ]


def differences(reference, candidate, offsets):
    ref_rgb, test_rgb, signed = [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]
    absolute_total, squared_total, maximum, outliers = 0.0, 0.0, 0.0, 0
    for offset in offsets:
        for channel in range(3):
            lhs = reference[offset + channel]
            rhs = candidate[offset + channel]
            delta = rhs - lhs
            distance = abs(delta)
            ref_rgb[channel] += lhs
            test_rgb[channel] += rhs
            signed[channel] += delta
            absolute_total += distance
            squared_total += delta * delta
            maximum = max(maximum, distance)
            outliers += distance > EDGE_THRESHOLD
    count = len(offsets)
    return {
        "pixels": count,
        "reference_mean_rgb": [total / count for total in ref_rgb],
        "candidate_mean_rgb": [total / count for total in test_rgb],
        "signed_mean_delta_rgb": [total / count for total in signed],
        "mae": absolute_total / (count * 3),
        "rmse": sqrt(squared_total / (count * 3)),
        "max_abs_delta": maximum,
        "channels_abs_delta_above_0_001": outliers,
    }


def edge_offsets(cpu_normals, gpu_normals, width, height):
    # The PFM is bottom-up. Adjacency and dilation are invariant under vertical flip.
    def changed(a, i, b, j):
        return any(abs(a[3 * i + c] - b[3 * j + c]) > EDGE_THRESHOLD for c in range(3))

    normal_mismatches = set()
    edges = set()
    for i in range(width * height):
        if changed(cpu_normals, i, gpu_normals, i):
            normal_mismatches.add(i)
        x, y = i % width, i // width
        for j in ([i + 1] if x + 1 < width else []) + ([i + width] if y + 1 < height else []):
            if changed(cpu_normals, i, cpu_normals, j):
                edges.update((i, j))
    edges.update(normal_mismatches)
    padded = {
        row * width + col
        for i in edges
        for row in range(max(0, i // width - 1), min(height, i // width + 2))
        for col in range(max(0, i % width - 1), min(width, i % width + 2))
    }
    boundary = [3 * i for i in sorted(padded)]
    interior = [3 * i for i in range(width * height) if i not in padded]
    return boundary, interior, len(normal_mismatches)


def cornell(output, threads):
    renders = [
        render(output, binary, f"cornell-{binary}-normals", "cornell", CORNELL, 42, threads,
               view="normals", png=binary == "gpu-offline")
        for binary in ("cpu", "gpu-offline")
    ]
    normals = [linear_image(output, m["label"], CORNELL) for m in renders]
    boundary, interior, normal_mismatches = edge_offsets(*normals, *CORNELL[:2])
    offsets = {name: region_offsets(crop, *CORNELL[:2]) for name, crop in CROPS.items()}
    independent, matched = [], []
    for seed, alternate in SEED_PAIRS:
        labels = []
        for binary, start in (("cpu", seed), ("cpu", alternate), ("gpu-offline", seed)):
            label = f"cornell-{binary}-{start}"
            renders.append(render(output, binary, label, "cornell", CORNELL, start, threads,
                                  png=binary == "gpu-offline"))
            labels.append(label)
        reference, alternate_image, gpu = [linear_image(output, label, CORNELL) for label in labels]
        independent.append({
            "seeds": [seed, alternate],
            "regions": {name: differences(reference, alternate_image, pixels)
                        for name, pixels in offsets.items()},
        })
        matched.append({
            "seed": seed,
            "regions": {name: differences(reference, gpu, pixels) for name, pixels in offsets.items()},
            "geometry_boundary": differences(reference, gpu, boundary),
            "interior": differences(reference, gpu, interior),
        })

    ceilings = {}
    violations = []
    for name in offsets:
        regions = [trial["regions"][name] for trial in independent]
        mae_limit = max(region["mae"] for region in regions) + TOLERANCE
        signed_limits = [
            max(abs(region["signed_mean_delta_rgb"][c]) for region in regions) + TOLERANCE
            for c in range(3)
        ]
        ceilings[name] = {"mae": mae_limit, "abs_signed_mean_delta_rgb": signed_limits}
        for trial in matched:
            region = trial["regions"][name]
            if region["mae"] > mae_limit or any(
                abs(delta) > limit for delta, limit in zip(region["signed_mean_delta_rgb"], signed_limits)
            ):
                violations.append({"seed": trial["seed"], "region": name})
    return {
        "width_height_spp": CORNELL,
        "regions_xyxy_top_left_exclusive_end": CROPS,
        "numerical_tolerance": TOLERANCE,
        "normal_delta_threshold": EDGE_THRESHOLD,
        "normal_mismatch_pixels": normal_mismatches,
        "independent_cpu_pairs": independent,
        "matched_cpu_gpu": matched,
        "ceilings": ceilings,
        "passed": not violations,
        "violations": violations,
        "renders": renders,
    }


def sponza(output, threads):
    diagnostic_runs = []
    for view in ("beauty", "normals"):
        for binary in ("cpu", "gpu-offline"):
            diagnostic_runs.append(render(
                output, binary, f"sponza-check-{binary}-{view}", "sponza", SPONZA_CHECK, 42, threads,
                view=view, png=binary == "gpu-offline",
            ))
    stats = {}
    for ref, test in zip(diagnostic_runs[::2], diagnostic_runs[1::2]):
        width, height, _ = SPONZA_CHECK
        images = [linear_image(output, item["label"], SPONZA_CHECK) for item in (ref, test)]
        stats[test["label"].rsplit("-", 1)[1]] = differences(
            *images, range(0, width * height * 3, 3)
        )
    sweep = {8: [], 16: []}
    power_before_timings = power_snapshot()
    for trial in range(TRIALS):
        for group in ((8, 16) if trial % 2 == 0 else (16, 8)):
            sweep[group].append(render(
                output, "gpu-offline", f"sponza-{group}x{group}-trial-{trial + 1}",
                "sponza", WORKGROUP_SWEEP, 42, threads, group=group, png=True, linear=False,
            ))
    images = {run["sha256"][f'{run["label"]}.png'] for runs in sweep.values() for run in runs}
    if len(images) != 1:
        raise RuntimeError("Workgroup trials produced different display images")
    medians = {
        group: median(run["timings"]["render_seconds"] for run in runs)
        for group, runs in sweep.items()
    }
    selected = min(medians, key=medians.get)
    full = [
        render(output, "gpu-offline", f"sponza-full-{i + 1}", "sponza", SPONZA_FULL, 42,
               threads, group=selected, png=True, linear=i == 0)
        for i in range(TRIALS)
    ]
    if len({run["sha256"][f'{run["label"]}.png'] for run in full}) != 1:
        raise RuntimeError("Full-resolution trials produced different display images")
    medians_full = {
        key: median(run["timings"][key] for run in full)
        for key in ("import_seconds", "setup_seconds", "render_seconds", "gpu_seconds",
                    "decode_seconds", "encode_seconds")
        if all(run["timings"][key] is not None for run in full)
    }
    return {
        "power_before_timings": power_before_timings,
        "power_after_timings": power_snapshot(),
        "diagnostic": {"width_height_spp": SPONZA_CHECK, "stats": stats, "renders": diagnostic_runs},
        "workgroup_sweep": {"width_height_spp": WORKGROUP_SWEEP, "trials": sweep,
                            "median_render_seconds": medians, "selected": selected},
        "full": {"width_height_spp": SPONZA_FULL, "trials": full, "median_seconds": medians_full,
                 "target_seconds": 10, "target_met": medians_full["render_seconds"] < 10},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--threads", type=int, default=8)
    parser.add_argument("--output", type=Path, default=ROOT / "out" / "stage-3" / "measured")
    args = parser.parse_args()
    if args.threads < 1:
        parser.error("--threads must be positive")
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    asset = json.loads((ROOT / "assets/crytek-sponza.json").read_text())
    for filename, expected in asset["files"].items():
        path = ROOT / "assets/raw/crytek_sponza" / filename
        if not path.is_file() or file_hash(path) != expected:
            parser.error(f"Missing or mismatched Sponza asset {path}. Run scripts/fetch_sponza.py.")
    report = {
        "source_commit": command("git", "rev-parse", "HEAD"),
        "source_dirty": bool(command("git", "status", "--porcelain")),
        "timestamp": datetime.now().astimezone().isoformat(),
        "host": {
            "architecture": platform.machine(),
            "platform": platform.system(),
            "version": platform.mac_ver()[0] if sys.platform == "darwin" else platform.release(),
            "logical_cpus": os.cpu_count(),
            "power_at_start": power_snapshot(),
            "rustc": command("rustc", "--version", "--verbose"),
        },
        "workload": {"profile": "release", "cpu_threads": args.threads, "bounce_cap": 3,
                     "integrator": "nee", "dispatch_spp": DISPATCH_SPP, "sponza_seed": 42,
                     "sponza_asset_id": asset["asset_id"], "sponza_asset_sha256": asset["files"]},
    }
    if sys.platform == "darwin":
        report["host"].update({
            "model": command("sysctl", "-n", "hw.model"),
            "os_build": command("sw_vers", "-buildVersion"),
            "cpu": command("sysctl", "-n", "machdep.cpu.brand_string"),
            "memory_bytes": int(command("sysctl", "-n", "hw.memsize")),
        })
    native_run(output, "sentinel", [str(ROOT / "target/release/gpu-offline"), "--sentinel"])
    report["sentinel"] = (output / "sentinel.log").read_text().strip()
    report["cornell"] = cornell(output, args.threads)
    report["adapter"] = {
        line.split("=", 1)[0]: line.split("=", 1)[1]
        for line in (output / "cornell-gpu-offline-42.log").read_text().splitlines()
        if line.startswith(("adapter=", "adapter_limits=", "device_limits="))
    }
    path = output / "stage-3-benchmarks.json"
    path.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
    if not report["cornell"]["passed"]:
        raise RuntimeError(f"Cornell linear parity failed. See {path}.")
    report["sponza"] = sponza(output, args.threads)
    path.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
    print(f"Cornell parity passed. Report at {path}", flush=True)


if __name__ == "__main__":
    main()
