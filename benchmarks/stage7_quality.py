"""Colour, patch, calibration and reference checks for the Stage 7 captures."""
import argparse
import hashlib
import json
import math
from pathlib import Path

import numpy as np
from PIL import Image

from stage7_prepare import PROTOCOL, ROOT

# CSS Color 4 conversions.js, sRGB (D65) to XYZ and Bradford adaptation to D50.
SRGB_XYZ = np.array([
    [506752 / 1228815, 87881 / 245763, 12673 / 70218],
    [87098 / 409605, 175762 / 245763, 12673 / 175545],
    [7918 / 409605, 87881 / 737289, 1001167 / 1053270],
])
D65_D50 = np.array([
    [1.0479297925449969, 0.022946870601609652, -0.05019226628920524],
    [0.02962780877005599, 0.9904344267538799, -0.017073799063418826],
    [-0.009243040646204504, 0.015055191490298152, 0.7518742814281371],
])
D50 = np.array([0.3457 / 0.3585, 1, (1 - 0.3457 - 0.3585) / 0.3585])
XYZ_D50 = D65_D50 @ SRGB_XYZ
EXTENT = PROTOCOL["extent"]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def save(path, data):
    path.write_text(json.dumps(data, indent=2, allow_nan=False) + "\n")


def load(path):
    return json.loads(path.read_text())


def png(path):
    with Image.open(path) as im:
        if list(im.size) != EXTENT:
            raise ValueError(f"{path}: expected {EXTENT}")
        return np.asarray(im.convert("RGB"), dtype=np.float64) / 255


def pfm(path):
    with path.open("rb") as source:
        if source.readline().strip() != b"PF":
            raise ValueError(f"{path}: expected an RGB PFM")
        width, height = map(int, source.readline().split())
        if [width, height] != EXTENT or float(source.readline()) != -1:
            raise ValueError(f"{path}: expected a little-endian {EXTENT} PFM")
        data = np.frombuffer(source.read(), dtype="<f4").reshape(height, width, 3)[::-1]
    if not np.isfinite(data).all() or np.any(data < 0):
        raise ValueError(f"{path}: invalid linear radiance")
    return data.astype(np.float64)


def linear(srgb):
    return np.where(srgb <= .04045, srgb / 12.92, ((srgb + .055) / 1.055) ** 2.4)


def display(radiance):
    rgb = radiance / (1 + radiance)
    srgb = np.where(rgb <= .0031308, 12.92 * rgb, 1.055 * rgb ** (1 / 2.4) - .055)
    return np.rint(255 * srgb).astype(np.uint8)


def lab(rgb):
    xyz = (rgb @ XYZ_D50.T) / D50
    f = np.where(xyz > 216 / 24389, np.cbrt(xyz), (xyz * (24389 / 27) + 16) / 116)
    x, y, z = np.moveaxis(f, -1, 0)
    return np.stack((116 * y - 16, 500 * (x - y), 200 * (y - z)), axis=-1)


def delta_e00(first, second):
    # Sharma, Wu and Dalal (2005), with unit parametric factors.
    l1, a1, b1 = np.moveaxis(first, -1, 0)
    l2, a2, b2 = np.moveaxis(second, -1, 0)
    average_c = (np.hypot(a1, b1) + np.hypot(a2, b2)) * .5
    g = .5 * (1 - np.sqrt(average_c ** 7 / (average_c ** 7 + 25 ** 7)))
    a1, a2 = (1 + g) * a1, (1 + g) * a2
    c1, c2 = np.hypot(a1, b1), np.hypot(a2, b2)
    h1 = np.mod(np.degrees(np.arctan2(b1, a1)), 360)
    h2 = np.mod(np.degrees(np.arctan2(b2, a2)), 360)
    hue_diff = h2 - h1
    chromatic = (c1 * c2) != 0
    # Treat numerical representations of exactly 180 degrees as the same branch.
    across = np.abs(hue_diff) > 180 + 1e-12
    dh = np.where(chromatic, np.where(across, hue_diff - 360 * np.sign(hue_diff), hue_diff), 0)
    delta_h = 2 * np.sqrt(c1 * c2) * np.sin(np.radians(dh * .5))
    mean_h = h1 + h2
    mean_h = np.where(chromatic, .5 * np.where(across, np.where(mean_h < 360, mean_h + 360, mean_h - 360), mean_h), mean_h)
    mean_l, mean_c = (l1 + l2) * .5, (c1 + c2) * .5
    cos = lambda h: np.cos(np.radians(h))
    t = 1 - .17 * cos(mean_h - 30) + .24 * cos(2 * mean_h) + .32 * cos(3 * mean_h + 6) - .20 * cos(4 * mean_h - 63)
    rotation = -2 * np.sqrt(mean_c ** 7 / (mean_c ** 7 + 25 ** 7)) * np.sin(
        np.radians(60 * np.exp(-((mean_h - 275) / 25) ** 2)))
    l = (l2 - l1) / (1 + .015 * (mean_l - 50) ** 2 / np.sqrt(20 + (mean_l - 50) ** 2))
    c = (c2 - c1) / (1 + .045 * mean_c)
    h = delta_h / (1 + .015 * mean_c * t)
    return np.sqrt(np.maximum(l*l + c*c + h*h + rotation*c*h, 0))


def region(roi, rgb):
    x0, y0, x1, y1 = roi
    return rgb[y0:y1, x0:x1]


def regions(pose):
    return {name: value[pose] if isinstance(value, dict) else value
            for name, value in PROTOCOL["regions"].items()}


def calibration(output, verify):
    configured = PROTOCOL["calibration"]
    roi = regions(configured["pose"])[configured["region"]]
    direct = output / "calibration-direct.pfm"
    raw = output / ("calibration-scaled.png" if verify else "calibration-unscaled.png")
    y = SRGB_XYZ[1]
    expected = float(np.mean(region(roi, pfm(direct)) @ y))
    rendered = linear(region(roi, png(raw)))
    if not 0 < rendered.mean() < 1 or np.any(rendered >= 1):
        raise ValueError("Calibration patch is black or clipped")
    actual = float(np.mean((rendered / (1 - rendered)) @ y))
    path = output / "calibration.json"
    if verify:
        saved = load(path)
        relative = abs(actual - expected) / expected
        if relative >= .01:
            raise ValueError(f"Calibrated patch differs by {100*relative:.2f}%")
        saved.update(scaled_patch_y=actual, residual_relative=relative, scaled_png_sha256=digest(raw))
    else:
        saved = dict(configured, roi=roi, light_scale=expected / actual, reference_patch_y=expected,
                     unscaled_patch_y=actual, reference_pfm_sha256=digest(direct), unscaled_png_sha256=digest(raw))
    save(path, saved)
    print(json.dumps(saved, indent=2))


def metrics(rgb, ref):
    rmse = float(np.sqrt(np.mean((rgb - ref) ** 2)))
    return {"rmse": rmse, "psnr_db": -20 * math.log10(rmse) if rmse else None,
            "mean_delta_e00": float(delta_e00(lab(rgb), lab(ref)).mean())}


def score(output):
    official = output / "ciede2000testdata.txt"
    cases = np.loadtxt(official)
    difference = np.abs(delta_e00(cases[:, :3], cases[:, 3:6]) - cases[:, 6])
    if len(cases) != 34 or difference.max() >= 0.00005:
        raise ValueError(f"CIEDE2000 failed the published cases: {difference.max()}")
    np.testing.assert_allclose(lab(np.array([[0., 0., 0.], [1., 1., 1.]])),
                               [[0., 0., 0.], [100., 0., 0.]], atol=1e-5)
    captures = load(output / "captures.json")
    quality = []
    for config in PROTOCOL["captures"]:
        pose = config["id"]
        patches = {"full": [0, 0, *EXTENT], **regions(pose)}
        references = [output / f"{pose}-ref-{stream}.pfm" for stream in ("a", "b")]
        raw = [pfm(path) for path in references]
        for path, rgb in zip(references, raw, strict=True):
            expected = np.rint(png(path.with_suffix(".png")) * 255).astype(np.int16)
            if np.max(np.abs(expected - display(rgb))) > 1:
                raise ValueError(f"{path}: independent display transfer differs from Lumen")
        combined = display((raw[0] + raw[1]) / 2)
        Image.fromarray(combined).save(output / f"{pose}-reference.png")
        ref = linear(combined / 255)
        independent = [linear(display(value) / 255) for value in raw]

        inputs = {entry["name"].removeprefix(f"{pose}-").removesuffix(".png"): entry
                  for entry in captures if entry["id"] == pose}
        materials = {}
        for method, entry in inputs.items():
            path = output / entry["name"]
            if digest(path) != entry["sha256"]:
                raise ValueError(f"{path}: capture hash changed")
            materials[method] = linear(png(path))
        # Primitive IDs are random colors. Any nonzero channel means a hit.
        gpu_mask = np.max(png(output / f"{pose}-mask.png"), axis=-1) > 0
        mask = inputs["three"]["mask"]
        mask_path = output / mask["name"]
        if digest(mask_path) != mask["sha256"]:
            raise ValueError(f"{mask_path}: mask hash changed")
        web_mask = np.max(png(mask_path), axis=-1) > .5
        iou = float(np.count_nonzero(web_mask & gpu_mask) / np.count_nonzero(web_mask | gpu_mask))
        if iou < .998:
            raise ValueError(f"{pose}: silhouette alignment IoU {iou:.6f}")
        scores = {}
        for label, roi in patches.items():
            noise = metrics(*(region(roi, image) for image in independent))
            estimates = {}
            for method, pixels in materials.items():
                estimates[method] = {
                    **metrics(region(roi, pixels), region(roi, ref)),
                    "against_independent_streams": [
                        metrics(region(roi, pixels), region(roi, image)) for image in independent
                    ],
                }
            comparison = {}
            for method in ("lumen-1", f"lumen-{PROTOCOL['quality']['settled_spp']}"):
                outcomes = {}
                for metric in ("rmse", "mean_delta_e00"):
                    a, b = estimates[method], estimates["three"]
                    gap = a[metric] - b[metric]
                    stream_gaps = [s[metric] - t[metric] for s, t in zip(
                        a["against_independent_streams"], b["against_independent_streams"], strict=True)]
                    distinguishes = abs(gap) > noise[metric] and all(v * gap > 0 for v in stream_gaps)
                    outcomes[metric] = ("three" if gap > 0 else method) if distinguishes else "inconclusive"
                comparison[method] = outcomes
            scores[label] = {
                "bounds_xyxy": roi, "pixels": (roi[2] - roi[0]) * (roi[3] - roi[1]),
                "streams_disagree": noise, "methods": estimates, "comparison_with_three": comparison,
            }
        quality.append({
            **config,
            "silhouette_iou": iou,
            "reference_files": [{"pfm": path.name, "sha256": digest(path)} for path in references],
            "scores": scores,
        })
    save(output / "quality.json", {
        "ciede2000_validation": {"cases": len(cases), "max_abs_error": float(difference.max()),
                                "data_sha256": digest(official)},
        "settings": PROTOCOL["quality"], "poses": quality,
    })
    print("Official CIEDE2000 cases, display transfer and three silhouettes passed.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("calibrate", "verify-calibration", "score"))
    parser.add_argument("--output", type=Path, default=ROOT / "out/stage-7")
    args = parser.parse_args()
    if args.action == "score":
        score(args.output)
    else:
        calibration(args.output, args.action == "verify-calibration")


if __name__ == "__main__":
    main()
