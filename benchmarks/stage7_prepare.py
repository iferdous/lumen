#!/usr/bin/env python3
"""Prepare the isolated browser harness and render native Cornell references."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parent.parent
SETTINGS = ROOT / "benchmarks/paths/stage7-v1.json"
HARNESS = ROOT / "benchmarks/browser"
DEPENDENCIES = ROOT / ".cache/stage7-node"
PROTOCOL = json.loads(SETTINGS.read_text())


def prepare(output):
    site = output / "serve/lumen"
    if not (site / "renderer/lumen-web_bg.wasm").is_file():
        raise SystemExit("Build the release Trunk bundle into the stage's serve/lumen directory first.")
    for name in ("package.json", "package-lock.json"):
        DEPENDENCIES.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(HARNESS / name, DEPENDENCIES / name)
    subprocess.run(
        ["npm", "ci", "--prefix", str(DEPENDENCIES), "--cache", str(ROOT / ".cache/npm"),
         "--ignore-scripts", "--no-audit", "--no-fund"],
        check=True,
    )
    leaf = site / "benchmark"
    vendor = leaf / "vendor"
    vendor.mkdir(parents=True, exist_ok=True)
    package = DEPENDENCIES / "node_modules/three"
    for name in ("three.module.min.js", "three.core.min.js"):
        shutil.copyfile(package / "build" / name, vendor / name)
    shutil.copyfile(package / "LICENSE", vendor / "three-LICENSE.txt")
    for name in ("index.html", "run.mjs", "three-baseline.mjs"):
        shutil.copyfile(HARNESS / name, leaf / name)
    shutil.copyfile(SETTINGS, leaf / "settings.json")
    subprocess.run([ROOT / "target/release/benchmark_fixture", leaf], check=True)


def references(output):
    output.mkdir(parents=True, exist_ok=True)
    width, height = map(str, PROTOCOL["extent"])
    captures = PROTOCOL["captures"]
    calibration = PROTOCOL["calibration"]
    quality = PROTOCOL["quality"]
    center = next(pose for pose in captures if pose["id"] == calibration["pose"])
    jobs = [("calibration-direct", center, "direct-only", calibration["spp"], calibration["seed"])]
    for pose in captures:
        jobs.append((f"{pose['id']}-mask", pose, "primitive-id", 1, quality["reference_seeds"][0]))
        for stream, seed in zip(("a", "b"), quality["reference_seeds"], strict=True):
            jobs.append((f"{pose['id']}-ref-{stream}", pose, "beauty", quality["reference_spp"], seed))
    for name, pose, view, spp, seed in jobs:
        command = [
            str(ROOT / "target/release/gpu-offline"), "--scene", "cornell",
            "--width", width, "--height", height, "--path-time", str(pose["seconds"]),
            "--spp", str(spp), "--seed", str(seed), "--bounces", str(quality["bounce_cap"]),
            "--samples-per-dispatch", "16", "--view", view, "--output", str(output / f"{name}.png"),
        ]
        if view != "primitive-id":
            command += ["--linear-output", str(output / f"{name}.pfm")]
        print(f"{name} · {spp} spp · seed {seed}", flush=True)
        with (output / f"{name}.log").open("w") as log:
            print(json.dumps(command), file=log, flush=True)
            subprocess.run(command, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT, check=True)
    print(f"Native references saved to {output}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("prepare", "references"))
    parser.add_argument("--output", type=Path, default=ROOT / "out/stage-7")
    args = parser.parse_args()
    output = args.output.resolve()
    if args.action == "prepare":
        prepare(output)
    else:
        references(output)


if __name__ == "__main__":
    main()
