#!/usr/bin/env bash
# Run from a source checkout or from the source/ directory of a binary release.
set -euo pipefail
cd "$(dirname "$0")/.."
name=hypr-share-picker-linux-$(uname -m)
cache=${PICKER_ARCHIVES:-$PWD/archives}
if [[ ! -d $cache ]]; then cache=${PICKER_ARCHIVES:-$PWD/target/archives}; fi
mkdir -p "$cache" target
cache=$(realpath "$cache")
work=$(mktemp -d "$PWD/target/standalone.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
out=$work/$name
mkdir -p "$out/source/archives" "$out/licenses"

PICKER_ARCHIVES="$cache" bash packaging/prepare.sh "$work"
for lib in hyprutils hyprlang; do
    cp "$work/$lib.tar.gz" "$out/source/archives/"
    cp "$work/$lib/LICENSE" "$out/licenses/$lib.txt"
done

# Keep artifacts separate from the ordinary, dynamically linked Cargo build.
export PICKER_STATIC_DEPS=$work CARGO_TARGET_DIR="$PWD/target/standalone"
if [[ ${1:-} == --test ]]; then
    XDG_CONFIG_HOME="$work/empty" cargo test --release --locked --features portable
fi
cargo build --release --locked --features portable
bin=$CARGO_TARGET_DIR/release/hypr-share-picker
bash packaging/verify.sh standalone "$bin"
XDG_CONFIG_HOME="$work/empty" "$bin" --check-config >/dev/null
install -m755 "$bin" "$out/"
cp README.md LICENSE hypr-share-picker.conf "$out/"
cp -R src packaging Cargo.toml Cargo.lock build.rs README.md LICENSE hypr-share-picker.conf "$out/source/"
for license in "${GPL3_LICENSE:-}" ../licenses/GPL-3.0.txt /usr/share/licenses/spdx/GPL-3.0-only.txt /usr/share/common-licenses/GPL-3; do
    if [[ -f $license ]]; then cp "$license" "$out/licenses/GPL-3.0.txt"; break; fi
done
[[ -s $out/licenses/GPL-3.0.txt ]] || { echo 'Set GPL3_LICENSE to the GNU GPL v3 license text' >&2; exit 1; }
cp packaging/RELINK.md "$out/"
tar -czf "$work/$name.tar.gz" -C "$work" "$name"
mv "$work/$name.tar.gz" target/
(cd target && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "Created target/$name.tar.gz"
