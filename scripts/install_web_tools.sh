#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
downloads="$root/.cache/web-tools"
bin="$root/.cache/bin"
mkdir -p "$downloads" "$bin"
trunk_tag=v0.22.2
bindgen_tag=0.2.130
binaryen_tag=version_133

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) target=aarch64-apple-darwin; binaryen_platform=arm64-macos ;;
  Darwin-x86_64) target=x86_64-apple-darwin; binaryen_platform=x86_64-macos ;;
  Linux-x86_64) target=x86_64-unknown-linux-gnu; binaryen_platform=x86_64-linux ;;
  *)
    printf 'Install Trunk %s, wasm-bindgen %s, and Binaryen %s from their release pages.\n' \
      "$trunk_tag" "$bindgen_tag" "$binaryen_tag" >&2
    exit 1
    ;;
esac

install_release() {
  local name="$1" base_url="$2" file="$3" digest_file="$4" executable="$5"
  local dir="$downloads/$name"
  if [[ ! -x "$dir/$executable" ]]; then
    mkdir -p "$dir"
    curl --proto '=https' --fail --silent --show-error --location --retry 2 \
      --output "$dir/$file" "$base_url/$file"
    curl --proto '=https' --fail --silent --show-error --location --retry 2 \
      --output "$dir/$digest_file" "$base_url/$digest_file"
    local expected actual
    expected="$(awk 'NR == 1 { print $1 }' "$dir/$digest_file")"
    actual="$(shasum -a 256 "$dir/$file" | awk '{ print $1 }')"
    if [[ "$expected" != "$actual" ]]; then
      printf 'SHA-256 mismatch for %s\n' "$file" >&2
      exit 1
    fi
    tar -xzf "$dir/$file" -C "$dir"
  fi
  ln -sfn "$dir/$executable" "$bin/$(basename "$executable")"
}

trunk_file="trunk-$target.tar.gz"
install_release "trunk-$trunk_tag" "https://github.com/trunk-rs/trunk/releases/download/$trunk_tag" \
  "$trunk_file" "$trunk_file.sha256" trunk

bindgen_target="$target"
# The x86 Linux bindgen CLI ships as a musl binary.
if [[ "$target" == x86_64-unknown-linux-gnu ]]; then
  bindgen_target=x86_64-unknown-linux-musl
fi
bindgen_dir="wasm-bindgen-$bindgen_tag-$bindgen_target"
bindgen_file="$bindgen_dir.tar.gz"
install_release "$bindgen_dir" "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/$bindgen_tag" \
  "$bindgen_file" "$bindgen_file.sha256sum" "$bindgen_dir/wasm-bindgen"

binaryen_dir="binaryen-$binaryen_tag"
binaryen_file="$binaryen_dir-$binaryen_platform.tar.gz"
install_release "$binaryen_dir" "https://github.com/WebAssembly/binaryen/releases/download/$binaryen_tag" \
  "$binaryen_file" "$binaryen_file.sha256" "$binaryen_dir/bin/wasm-opt"

"$bin/trunk" --version
"$bin/wasm-bindgen" --version
"$bin/wasm-opt" --version
