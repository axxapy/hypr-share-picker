#!/usr/bin/env bash
# Usage: arch-bin.sh vX.Y.Z ASSET_DIR OUTPUT_DIR (as a non-root Arch user).
set -euo pipefail
[[ $# == 3 && $1 =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 2
version=${1#v}
declare -A sums
for arch in x86_64 aarch64; do
    base=hypr-share-picker-linux-$arch
    archive=$2/$base.tar.gz
    sum=$(sha256sum < "$archive")
    sum=${sum%% *}
    [[ $(<"$archive.sha256") == "$sum  $base.tar.gz" ]] || { echo "Bad checksum for $base" >&2; exit 1; }
    bsdtar -tf "$archive" "$base/"{hypr-share-picker,hypr-share-picker.conf,LICENSE,README.md,RELINK.md,licenses/hyprlang.txt,licenses/hyprutils.txt,licenses/GPL-3.0.txt,source/archives/hyprlang.tar.gz,source/archives/hyprutils.tar.gz} >/dev/null
    sums[$arch]=$sum
done
mkdir -p "$3"
sed -e "s/@VERSION@/$version/g" -e "s/@X86_64@/${sums[x86_64]}/g" -e "s/@AARCH64@/${sums[aarch64]}/g" \
    "$(dirname "$0")/PKGBUILD-bin.in" > "$3/PKGBUILD"
(cd "$3" && makepkg --printsrcinfo > .SRCINFO)
