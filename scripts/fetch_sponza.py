#!/usr/bin/env python3
"""Prepare the pinned McGuire Sponza OBJ/MTL under assets/raw."""
import hashlib
import json
from pathlib import Path
import shutil
import tempfile
from urllib.request import urlopen
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]


def digest(path):
    with path.open("rb") as data:
        return hashlib.file_digest(data, "sha256").hexdigest()


def save_verified(source, dest, expected):
    if dest.is_file() and digest(dest) == expected:
        return
    with tempfile.NamedTemporaryFile(dir=dest.parent, prefix=f".{dest.name}.", delete=False) as data:
        temp = Path(data.name)
        try:
            with source() as upstream:
                shutil.copyfileobj(upstream, data)
            data.close()
            if digest(temp) != expected:
                raise ValueError(f"SHA-256 mismatch for {dest.name}")
            temp.replace(dest)
        finally:
            temp.unlink(missing_ok=True)


def main():
    manifest = json.loads((ROOT / "assets" / "crytek-sponza.json").read_text())
    dest = ROOT / "assets" / "raw" / "crytek_sponza"
    dest.mkdir(parents=True, exist_ok=True)
    archive = dest / "sponza.zip"
    save_verified(lambda: urlopen(manifest["archive_url"], timeout=60), archive, manifest["archive_sha256"])
    with ZipFile(archive) as bundle:
        for name, expected in manifest["files"].items():
            save_verified(lambda: bundle.open(name), dest / name, expected)
    print(f"Verified and prepared {dest / 'sponza.obj'}")


if __name__ == "__main__":
    main()
