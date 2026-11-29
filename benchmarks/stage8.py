#!/usr/bin/env python3
"""Reproduce the Stage 8 studio lighting study and the Cornell convergence check."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

import numpy as np


SCENE_EXTENT = (800, 600)
SEEDS = (42, 8153)
SAMPLES = 256
REGIONS = {  # x0, y0, x1, y1; origin at the top left, upper bounds excluded
    "knob_left": (305, 319, 330, 334),
    "knob_right": (470, 319, 495, 334),
    "floor_left": (147, 368, 160, 390),
    "floor_right": (640, 368, 653, 390),
}
LUMINANCE = (0.2126, 0.7152, 0.0722)


def read_pfm(path, extent):
    with path.open("rb") as source:
        if source.readline().strip() != b"PF":
            raise ValueError(f"{path}: expected an RGB PFM")
        width, height = map(int, source.readline().split())
        if (width, height) != extent or float(source.readline()) != -1:
            raise ValueError(f"{path}: expected little-endian RGB with extent {extent}")
        frame = np.frombuffer(source.read(), dtype="<f4").reshape(height, width, 3)[::-1]
    if not np.isfinite(frame).all() or np.any(frame < 0):
        raise ValueError(f"{path}: expected finite, nonnegative radiance")
    return frame.astype(np.float64)


def render(binary, stem, extent, samples, seed, *, side=None, preview=False):
    width, height = extent
    pfm = stem.with_suffix(".pfm")
    image_args = ["--output", str(pfm)]
    if preview:
        image_args += ["--linear-output", str(pfm)]
        image_args[1] = str(stem.with_suffix(".png"))
    command = [str(binary), "--scene", "studio-dial" if side else "cornell",
               "--width", str(width), "--height", str(height), "--spp", str(samples),
               "--seed", str(seed), "--bounces", "4" if side else "3",
               "--samples-per-dispatch", "16", *image_args]
    if side:
        command += ["--studio-light", side]
    with stem.with_suffix(".log").open("w") as log:
        subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, check=True)
    return read_pfm(pfm, extent)


def studio(binary, directory):
    directory.mkdir(parents=True, exist_ok=True)
    measurements = {}
    for side in ("left", "right"):
        runs = []
        for seed in SEEDS:
            stem = directory / f"{side}-seed-{seed}"
            frame = render(binary, stem, SCENE_EXTENT, SAMPLES, seed, side=side, preview=seed == SEEDS[0])
            log = stem.with_suffix(".log").read_text()
            if "device_type=Cpu" in log:
                raise ValueError("Expected a hardware renderer for the studio study")
            values = {name: float((frame[y0:y1, x0:x1] @ LUMINANCE).mean())
                      for name, (x0, y0, x1, y1) in REGIONS.items()}
            elapsed = re.search(r"\brender_seconds=([\d.]+)", log)
            runs.append({"seed": seed, "region_linear_y": values,
                         "render_seconds": float(elapsed[1]),
                         "linear_sha256": hashlib.sha256(stem.with_suffix(".pfm").read_bytes()).hexdigest()})
        measurements[side] = runs
    ratios = []
    for left, right in zip(measurements["left"], measurements["right"], strict=True):
        a, b = left["region_linear_y"], right["region_linear_y"]
        ratio = {"seed": left["seed"], "knob_left_left_over_right": a["knob_left"] / b["knob_left"],
                 "knob_right_right_over_left": b["knob_right"] / a["knob_right"],
                 "floor_left_left_over_right": a["floor_left"] / b["floor_left"],
                 "floor_right_right_over_left": b["floor_right"] / a["floor_right"]}
        if min(value for key, value in ratio.items() if key != "seed") < 1.10:
            raise ValueError(f"Expected a lighting-side contrast above 10%: {ratio}")
        ratios.append(ratio)
    return {"scene": "studio-dial-v1", "extent": SCENE_EXTENT, "spp_per_run": SAMPLES,
            "regions": REGIONS, "runs": measurements, "contrast_ratios": ratios}


def convergence(binary, directory):
    directory.mkdir(parents=True, exist_ok=True)
    extent = (80, 60)
    reference_seeds = (5101, 9341)
    reference = np.mean([
        render(binary, directory / f"reference-{seed}", extent, 1024, seed)
        for seed in reference_seeds
    ], axis=0)
    denominator = float(np.sqrt(np.mean(reference ** 2)))
    seeds = (11, 31, 73, 131, 307, 599)
    batches = {}
    for samples in (4, 16, 64):
        errors = []
        for seed in seeds:
            frame = render(binary, directory / f"spp-{samples}-seed-{seed}", extent, samples, seed)
            errors.append(float(np.sqrt(np.mean((frame - reference) ** 2))) / denominator)
        batches[samples] = {"nrmse": errors, "median": float(np.median(errors))}
    ratio = batches[64]["median"] / batches[4]["median"]
    if ratio > 0.65:
        raise ValueError(f"64-spp median error exceeded 65% of the 4-spp median: {ratio:.3f}")
    return {"scene": "cornell", "extent": extent, "trial_seeds": seeds,
            "reference_spp_per_seed": 1024, "reference_seeds": reference_seeds,
            "batches": batches, "ratio_64_over_4": ratio, "upper_limit": 0.65}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/gpu-offline"))
    parser.add_argument("--output", type=Path, default=Path("out/stage-8/evidence"))
    args = parser.parse_args()
    binary = args.binary.resolve()
    result = {"studio": studio(binary, args.output / "studio"),
              "convergence": convergence(binary, args.output / "convergence")}
    report = json.dumps(result, indent=2, allow_nan=False) + "\n"
    (args.output / "results.json").write_text(report, encoding="utf-8")
    print(report, end="")


if __name__ == "__main__":
    main()
