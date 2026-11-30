#!/usr/bin/env python3
"""Compare the CPU render and full CLI workflow for the same Sponza input."""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import re
from statistics import median
import subprocess
from time import perf_counter


WORKLOAD = [
    "--scene", "sponza", "--width", "64", "--height", "48", "--spp", "1",
    "--seed", "42", "--bounces", "3", "--threads", "1", "--integrator", "nee",
]
TIMINGS = re.compile(r"\b(import|bvh|render|encode)_seconds=([\d.]+)")
METHODS = ("brute-force", "sah")


def run(binary, output, traversal, trial):
    stem = output / f"{traversal}-{trial:02d}"
    image = stem.with_suffix(".pfm")
    cmd = [str(binary), *WORKLOAD, "--traversal", traversal, "--output", str(image)]
    with stem.with_suffix(".log").open("w", encoding="utf-8") as log:
        started = perf_counter()
        subprocess.run(cmd, stdout=log, stderr=subprocess.STDOUT, check=True)
        elapsed = perf_counter() - started
    phases = {name: float(amount) for name, amount in TIMINGS.findall(stem.with_suffix(".log").read_text())}
    expected = {"import", "render", "encode"}
    if traversal == "sah":
        expected.add("bvh")
    if phases.keys() != expected:
        raise ValueError(f"Unexpected phase timings in {stem.with_suffix('.log')}")
    return {
        "trial": trial,
        "phases_seconds": phases,
        "process_seconds": elapsed,
        "pfm_sha256": hashlib.sha256(image.read_bytes()).hexdigest(),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cpu", type=Path, default=Path("target/release/cpu"))
    parser.add_argument("--output", type=Path, default=Path("out/showcase/cpu"))
    args = parser.parse_args()
    output = args.output
    output.mkdir(parents=True, exist_ok=True)
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    runs = {method: [] for method in METHODS}
    for trial in range(1, 5):
        order = METHODS if trial % 2 else METHODS[::-1]
        for method in order:
            runs[method].append(run(args.cpu, output, method, trial))
    hashes = {result["pfm_sha256"] for rows in runs.values() for result in rows}
    medians = {
        method: {
            "render_seconds": median(row["phases_seconds"]["render"] for row in rows),
            "process_seconds": median(row["process_seconds"] for row in rows),
        }
        for method, rows in runs.items()
    }
    data = {
        "source_commit": revision,
        "platform": platform.platform(),
        "asset": "crytek-sponza-mcguire-full",
        "arguments": WORKLOAD,
        "output_format": "linear RGB PFM",
        "timing_boundary": "CLI startup through output file close; excludes build and asset fetch",
        "trials": runs,
        "medians": medians,
        "identical_output": len(hashes) == 1,
    }
    report = json.dumps(data, indent=2, allow_nan=False) + "\n"
    (output / "results.json").write_text(report, encoding="utf-8")
    print(json.dumps(medians, indent=2))
    if not data["identical_output"]:
        raise ValueError("Matched traversal runs produced different PFM files; inspect the saved evidence")


if __name__ == "__main__":
    main()
