#!/bin/sh
# Fetches the Yoga sources that compiler/tests/layout.rs checks `std/layout.uni` against, into
# compiler/target/yoga-v3.2.1 (or the folder given). Yoga is MIT-licensed C++ and is used only
# by that test; nothing else builds or links it.
set -eu
version=v3.2.1
commit=042f5013152eb81c1552dec945b88f7b95ca350f
here=$(cd "$(dirname "$0")" && pwd)
dest=${1:-"$here/../../target/yoga-$version"}
if [ -f "$dest/yoga/Yoga.h" ]; then
    echo "Yoga $version is at $dest"
    exit 0
fi
rm -rf "$dest.tmp"
git clone --quiet --depth 1 --branch "$version" https://github.com/facebook/yoga "$dest.tmp"
got=$(git -C "$dest.tmp" rev-parse HEAD)
if [ "$got" != "$commit" ]; then
    echo "Yoga $version is commit $got, not $commit" >&2
    exit 1
fi
mv "$dest.tmp" "$dest"
echo "Yoga $version fetched to $dest"
