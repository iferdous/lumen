#!/usr/bin/env python3
"""Verify the static entry point and local assets for a Pages project path."""
import argparse
from html.parser import HTMLParser
import json
from pathlib import Path
from urllib.parse import urljoin, urlsplit


class Bundle(HTMLParser):
    def __init__(self):
        super().__init__()
        self.references = []
        self.scripts = []

    def handle_starttag(self, tag, attrs):
        data = dict(attrs)
        if "data-trunk" in data:
            raise ValueError("Bundle contains an unprocessed Trunk asset")
        if tag in ("img", "script") and "src" in data:
            self.references.append(data["src"])
            if tag == "script":
                self.scripts.append(data["src"])
        if tag == "link" and data.get("rel") in ("stylesheet", "icon", "preload", "modulepreload"):
            self.references.append(data["href"])


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("dist", type=Path)
    cli.add_argument("base_path")
    args = cli.parse_args()
    base = args.base_path
    if not (base.startswith("/") and base.endswith("/")):
        cli.error("base_path must start and end with /")
    html = args.dist / "index.html"
    bundle = Bundle()
    bundle.feed(html.read_text())
    for reference in bundle.references:
        url = urlsplit(urljoin("https://example.test" + base, reference))
        if url.netloc != "example.test" or not url.path.startswith(base):
            raise ValueError(f"Asset escapes project path: {reference}")
        if not (args.dist / url.path.removeprefix(base)).is_file():
            raise ValueError(f"Missing asset at {url.path}")
        if "/renderer/" in url.path or url.path.endswith(".wasm"):
            raise ValueError(f"Renderer loads before user opt-in: {url.path}")
    if len(bundle.scripts) != 1:
        raise ValueError("Expected one page script")
    required = [
        "cornell-stage-3.png", "renderer/lumen-web.js", "renderer/lumen-web_bg.wasm",
        "LICENSE", "third-party-notices.txt", "rust-library-copyright.html",
    ]
    for asset in required:
        if not (args.dist / asset).is_file():
            raise ValueError(f"Missing bundle file: {asset}")
    if any(path.suffix.lower() in (".obj", ".mtl", ".zip", ".gltf", ".glb") for path in args.dist.rglob("*")):
        raise ValueError("Native scene assets slipped into the Cornell-only web bundle")
    report = {
        str(path.relative_to(args.dist)): path.stat().st_size
        for path in sorted(args.dist.rglob("*"))
        if path.is_file() and not path.name.startswith(".")
    }
    print(json.dumps({"public_path": base, "bundle_bytes": report}, indent=2))


if __name__ == "__main__":
    main()
