#!/bin/sh
# Fetches PngSuite, Willem van Schaik's PNG conformance images, that compiler/tests/image.rs
# decodes with `std/image.uni`, into compiler/target/pngsuite (or the folder given). They are
# taken from the copy in the image-rs/image-png repository at a pinned commit, and the 175
# images together must have the SHA-256 below (of `sha256sum *.png`, sorted by name). They are
# free to use (PngSuite.LICENSE); the test reads them only.
set -eu
# The checksum lists the files in glob order, which follows the locale: macOS sorts PngSuite.png
# among the lower-case names. The C locale sorts the same everywhere.
export LC_ALL=C
tag=v0.17.16
commit=fbf256669ff23594bf4c618b61fde6a52b79e088
sum=d53f09aa00701852694b854e0167ad18500f46a07bac08a15c738707e3fe43c9
here=$(cd "$(dirname "$0")" && pwd)
dest=${1:-"$here/../../target/pngsuite"}

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$@"
    else
        shasum -a 256 "$@"
    fi
}

check() {
    (cd "$1" && sha256 *.png | sha256 | cut -d ' ' -f 1)
}

if [ -f "$dest/basn0g01.png" ] && [ "$(check "$dest")" = "$sum" ]; then
    echo "PngSuite is at $dest"
    exit 0
fi
rm -rf "$dest.tmp" "$dest"
git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$tag" --filter=blob:none --sparse https://github.com/image-rs/image-png "$dest.tmp"
git -C "$dest.tmp" sparse-checkout set tests/pngsuite
got=$(git -C "$dest.tmp" rev-parse HEAD)
if [ "$got" != "$commit" ]; then
    echo "image-png $tag is commit $got, not $commit" >&2
    exit 1
fi
mkdir -p "$dest"
cp "$dest.tmp"/tests/pngsuite/*.png "$dest.tmp"/tests/pngsuite/PngSuite.LICENSE "$dest"
rm -rf "$dest.tmp"
if [ "$(check "$dest")" != "$sum" ]; then
    echo "the PngSuite images do not have the expected SHA-256" >&2
    rm -rf "$dest"
    exit 1
fi
echo "PngSuite fetched to $dest"
