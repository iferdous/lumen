#!/usr/bin/env python3
"""Measure the rendered studio patches and label them on a comparison plate."""
import argparse
import hashlib
import json
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

from stage8 import LUMINANCE, REGIONS, SCENE_EXTENT, read_pfm


PATCHES = (("A", "knob_left", "#c9f5ff"), ("B", "floor_left", "#ffda9d"))
SIDES = ("left", "right")


def measure(directory):
    measured = {}
    for side in SIDES:
        views = {}
        for view, name in (("beauty", f"{side}.pfm"), ("direct_only", f"{side}-direct.pfm")):
            path = directory / name
            frame = read_pfm(path, SCENE_EXTENT)
            patches = {}
            for label, region, _ in PATCHES:
                x0, y0, x1, y1 = REGIONS[region]
                patches[label] = float((frame[y0:y1, x0:x1] @ LUMINANCE).mean())
            views[view] = {"mean_linear_y": patches, "pfm_sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
        measured[side] = views
    return {
        "extent": SCENE_EXTENT,
        "spp": 256,
        "seed": 42,
        "regions": {label: {"location": region, "xyxy": REGIONS[region]} for label, region, _ in PATCHES},
        "linear_y_weights": LUMINANCE,
        "measurements": measured,
    }


def draw_plate(directory, output):
    width, height = 632, 474
    gutter, header = 12, 53
    plate = Image.new("RGB", (2 * width + gutter, height + header), "#181c22")
    draw = ImageDraw.Draw(plate)
    title_font = ImageFont.load_default(size=27)
    label_font = ImageFont.load_default(size=20)
    scale = width / SCENE_EXTENT[0]
    for index, side in enumerate(SIDES):
        offset = index * (width + gutter)
        with Image.open(directory / f"{side}.png") as source:
            if source.size != SCENE_EXTENT:
                raise ValueError(f"Expected an {SCENE_EXTENT} studio render")
            plate.paste(source.convert("RGB").resize((width, height), Image.Resampling.LANCZOS), (offset, header))
        draw.text((offset + 17, 12), f"Softbox {side}", fill="#f5f4f1", font=title_font)
        for label, region, color in PATCHES:
            x0, y0, x1, y1 = (round(value * scale) for value in REGIONS[region])
            box = (offset + x0, header + y0, offset + x1, header + y1)
            draw.rectangle((box[0] - 1, box[1] - 1, box[2] + 1, box[3] + 1), outline="#111419", width=4)
            draw.rectangle(box, outline=color, width=2)
            x, y = box[2] + 22, (box[1] + box[3]) // 2
            draw.line((box[2], y, x - 12, y), fill=color, width=2)
            draw.rounded_rectangle((x - 12, y - 13, x + 12, y + 13), radius=4, fill=color)
            draw.text((x, y), label, fill="#14191d", font=label_font, anchor="mm")
    plate.save(output / "studio.png", optimize=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path, help="Directory with matched beauty PNG/PFM and direct-only PFM files")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    data = measure(args.input)
    draw_plate(args.input, args.output)
    (args.output / "studio-patches.json").write_text(json.dumps(data, indent=2, allow_nan=False) + "\n")


if __name__ == "__main__":
    main()
