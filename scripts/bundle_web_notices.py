#!/usr/bin/env python3
"""Include the locked WASM dependency licenses in Trunk's deployment bundle."""
import json
import os
from pathlib import Path
import shutil
from subprocess import check_output


ROOT = Path(__file__).resolve().parent.parent
TARGET = "wasm32-unknown-unknown"
OPTIONS = ["--locked", "--offline", "--features", "web"]
MIT_OPTIONS = {
    "MIT", "MIT OR Apache-2.0", "Apache-2.0 OR MIT", "Zlib OR Apache-2.0 OR MIT",
    "MIT OR Apache-2.0 OR Zlib", "Unlicense OR MIT", "Apache-2.0/MIT",
    "(MIT OR Apache-2.0) AND Unicode-3.0",
}


def run(*args):
    return check_output(args, cwd=ROOT, encoding="utf-8")


def license_text(package):
    name, version, expression = (package[key] for key in ("name", "version", "license"))
    crate = Path(package["manifest_path"]).parent
    if expression == "Zlib":
        files = [crate / "LICENSE"]
    elif expression in MIT_OPTIONS:
        filenames = ["LICENSE-MIT", "LICENSE.MIT", "LICENSE-MIT.md", "LICENSE"]
        files = [next((crate / file for file in filenames if (crate / file).is_file()),
                      ROOT / "web/licenses" / f"{name}-{version}-MIT.txt")]
        if expression.endswith("AND Unicode-3.0"):
            files.append(crate / "LICENSE-UNICODE")
    else:
        raise ValueError(f"Review the license expression for {name} {version}: {expression}")
    return "\n\n".join(file.read_text(encoding="utf-8").strip() for file in files)


def main():
    staging = Path(os.environ["TRUNK_STAGING_DIR"])
    tree = run("cargo", "tree", *OPTIONS, "--target", TARGET, "--edges", "normal",
               "--prefix", "none", "--format", "{p}")
    metadata = json.loads(run("cargo", "metadata", *OPTIONS, "--filter-platform", TARGET,
                              "--format-version", "1"))
    crates = {tuple(line.split()[:2]) for line in tree.splitlines() if line}
    packages = sorted((p for p in metadata["packages"] if p["source"] is not None
                       and (p["name"], "v" + p["version"]) in crates),
                      key=lambda package: (package["name"], package["version"]))
    if len(packages) != len(crates) - len(metadata["workspace_members"]):
        raise ValueError("Could not match the locked WASM dependency tree to its notices")
    notices = [
        "Lumen web preview third-party notices",
        "The original Lumen code, procedural scene and its renders use the adjacent MIT LICENSE.\n"
        "Cornell University's Program of Computer Graphics originated the Cornell Box benchmark.\n"
        "The Lumen room and the rendered still are built from original procedural geometry.\n"
        "https://bowers.cornell.edu/cornell-box\n\n"
        "The adjacent rust-library-copyright.html contains the toolchain's Rust library notices.\n"
        "The Cargo list below includes macro crates in the locked WASM dependency graph, even\n"
        "when their code is used only during compilation. MIT is used where offered, with the\n"
        "additional Unicode terms for unicode-ident and Zlib terms for foldhash.",
    ]
    for package in packages:
        notices.append(f'[{package["name"]} {package["version"]}]\n{package["license"]}\n'
                       f'{package["repository"] or package["homepage"]}\n\n{license_text(package)}')
    (staging / "third-party-notices.txt").write_text("\n\n".join(notices) + "\n", encoding="utf-8")
    sysroot = Path(run("rustc", "--print", "sysroot").strip())
    shutil.copyfile(sysroot / "share/doc/rust/COPYRIGHT-library.html",
                    staging / "rust-library-copyright.html")
    shutil.copyfile(ROOT / "LICENSE", staging / "LICENSE")


if __name__ == "__main__":
    main()
