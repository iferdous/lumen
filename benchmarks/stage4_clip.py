#!/usr/bin/env python3
"""Add the live capture's recorded resolution and spp to an H.264 clip."""
import argparse
import json
from pathlib import Path
import subprocess

from PIL import Image, ImageDraw, ImageFont


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", type=Path, help="Directory from gpu-live --record")
    parser.add_argument("output", type=Path, help="Destination MP4")
    parser.add_argument("--ffmpeg", default="ffmpeg")
    args = parser.parse_args()
    report = json.loads((args.capture / "frames.json").read_text())
    width, height = report["surface_extent"]
    fps = report["playback_fps"]
    if width % 2 or height % 2:
        parser.error("H.264 yuv420p requires even surface dimensions")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    font = ImageFont.load_default(size=max(14, width // 44))
    command = [
        args.ffmpeg, "-hide_banner", "-loglevel", "error",
        "-f", "rawvideo", "-pixel_format", "rgb24", "-video_size", f"{width}x{height}",
        "-framerate", str(fps), "-i", "-", "-c:v", "libx264", "-crf", "19",
        "-pix_fmt", "yuv420p", "-movflags", "+faststart", "-n", str(args.output),
    ]
    with subprocess.Popen(command, stdin=subprocess.PIPE) as encoder:
        with encoder.stdin as stream:
            for index, frame in enumerate(report["frames"]):
                with Image.open(args.capture / frame["png"]) as source:
                    image = source.convert("RGB")
                if image.size != (width, height):
                    raise ValueError(f'{frame["png"]} changed surface extent')
                iw, ih = frame["internal"]
                moving_start = report.get("moving_start", 0)
                moving = moving_start <= index < moving_start + report["moving_frames"]
                if report.get("subject") == "light":
                    activity = "Light moving" if moving else "Light held"
                else:
                    activity = "Moving" if moving else "Stationary"
                title = f'{activity}  |  {iw} x {ih}  |  {frame["spp"]} spp'
                draw = ImageDraw.Draw(image)
                left, top, right, bottom = draw.textbbox((18, 18), title, font=font)
                draw.rounded_rectangle((left - 8, top - 6, right + 8, bottom + 6),
                                       radius=5, fill=(18, 20, 24))
                draw.text((18, 18), title, font=font, fill=(246, 246, 248))
                stream.write(image.tobytes())
        if code := encoder.wait():
            raise SystemExit(f"ffmpeg exited {code}")


if __name__ == "__main__":
    main()
