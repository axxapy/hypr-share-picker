#!/usr/bin/env bash
# Generate the dynamic source package recipe and its exact source archive.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $# == 0 || $# == 2 ]] || { echo 'usage: arch.sh [PROJECT_URL RELEASE_ASSET_BASE_URL]' >&2; exit 2; }
for arg in "$@"; do
    [[ $arg =~ ^https://[a-zA-Z0-9./_+:~-]+$ ]] || { echo 'Expected an HTTPS URL' >&2; exit 2; }
done
git diff --quiet HEAD -- Cargo.toml Cargo.lock build.rs src LICENSE README.md hypr-share-picker.conf packaging || {
    echo 'Commit changes first: source is archived from HEAD.' >&2
    exit 1
}
version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
base=hypr-share-picker-$version
out=target/arch
mkdir -p "$out"
git archive --format=tar --prefix="$base/" HEAD | gzip -n > "$out/$base.tar.gz"
sha=$(sha256sum "$out/$base.tar.gz" | cut -d' ' -f1)
url=''
source=$base.tar.gz
if [[ $# == 2 ]]; then
    url="url='$1'"
    source="${2%/}/$source"
fi
while IFS= read -r line; do
    line=${line//@VERSION@/$version}
    line=${line//@SHA256@/$sha}
    line=${line//@URL@/$url}
    printf '%s\n' "${line//@SOURCE@/$source}"
done < packaging/PKGBUILD.in > "$out/PKGBUILD"
(cd "$out" && makepkg --printsrcinfo > .SRCINFO)
echo "Created $out/{PKGBUILD,.SRCINFO,$base.tar.gz}"
