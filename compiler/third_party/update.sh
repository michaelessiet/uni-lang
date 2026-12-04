#!/bin/sh
# Brings the vendored C and C++ libraries in this folder to the versions pinned below: fetches
# each release, checks it against its pinned hash or commit, and copies in the sources that
# `std font` compiles, every header they include and their licences, and the Vulkan headers
# `std ui.gpu` compiles against, and nothing else
# (README.md). Run it from anywhere; it needs curl, tar with xz, git, a C and a C++ compiler.
#
#   sh compiler/third_party/update.sh
#
# To move to a new release, change the version and its hash or commit here, run the script,
# build and run the font tests (compiler/tests/font.rs), and update README.md.
set -eu

HARFBUZZ_VERSION=15.2.0
HARFBUZZ_SHA256=e2ec49090744383cdbe7df808c1cedaafba06a97be8dc4211fe546ba585f12cb
FREETYPE_VERSION=2.15.0
FREETYPE_TAG=VER-2-15-0
FREETYPE_COMMIT=37515cf56ba3349656049edbed89ffc6f6466f2d
VULKAN_HEADERS_TAG=v1.3.275
VULKAN_HEADERS_COMMIT=acfab6aba75fef5a054ad0e30e4a73081ad38492

here=$(cd "$(dirname "$0")" && pwd)
native="$here/../std/native"
work=$(mktemp -d 2> /dev/null || mktemp -d -t uni-third-party)
trap 'rm -rf "$work"' EXIT
CC=${CC:-cc}
CXX=${CXX:-c++}

sha256() {
    if command -v sha256sum > /dev/null 2>&1; then sha256sum "$1" | cut -d ' ' -f 1; else shasum -a 256 "$1" | cut -d ' ' -f 1; fi
}

# copy_closure SRC_ROOT DEST_ROOT: the files listed on standard input, relative to SRC_ROOT.
copy_closure() {
    while read -r f; do
        mkdir -p "$2/$(dirname "$f")"
        cp "$1/$f" "$2/$f"
    done
}

# deps ROOT COMPILER FLAGS... FILE...: the files under ROOT that the sources include, relative.
deps() {
    root=$1
    shift
    (cd "$root" && "$@" -MM -MT x) | tr ' \\' '\n\n' | sed -e '/^$/d' -e '/^x:$/d' -e 's#^\./##' | grep -v '^/' | sort -u
}

# ---- HarfBuzz: the release archive.
echo "HarfBuzz $HARFBUZZ_VERSION"
curl -fsSL -o "$work/harfbuzz.tar.xz" "https://github.com/harfbuzz/harfbuzz/releases/download/$HARFBUZZ_VERSION/harfbuzz-$HARFBUZZ_VERSION.tar.xz"
got=$(sha256 "$work/harfbuzz.tar.xz")
if [ "$got" != "$HARFBUZZ_SHA256" ]; then
    echo "harfbuzz-$HARFBUZZ_VERSION.tar.xz has SHA-256 $got, not $HARFBUZZ_SHA256" >&2
    exit 1
fi
tar -xJf "$work/harfbuzz.tar.xz" -C "$work"
hb="$work/harfbuzz-$HARFBUZZ_VERSION"

# ---- FreeType: the release tag, from its GitHub mirror.
echo "FreeType $FREETYPE_VERSION"
git clone --quiet --depth 1 --branch "$FREETYPE_TAG" https://github.com/freetype/freetype "$work/freetype" 2> /dev/null
got=$(git -C "$work/freetype" rev-parse HEAD)
if [ "$got" != "$FREETYPE_COMMIT" ]; then
    echo "FreeType $FREETYPE_TAG is commit $got, not $FREETYPE_COMMIT" >&2
    exit 1
fi
ft="$work/freetype"

# ---- The Vulkan headers: the release tag of Khronos's Vulkan-Headers.
echo "Vulkan-Headers $VULKAN_HEADERS_TAG"
git clone --quiet --depth 1 --branch "$VULKAN_HEADERS_TAG" https://github.com/KhronosGroup/Vulkan-Headers "$work/vulkan" 2> /dev/null
got=$(git -C "$work/vulkan" rev-parse HEAD)
if [ "$got" != "$VULKAN_HEADERS_COMMIT" ]; then
    echo "Vulkan-Headers $VULKAN_HEADERS_TAG is commit $got, not $VULKAN_HEADERS_COMMIT" >&2
    exit 1
fi
vk="$work/vulkan"

FT_SOURCES="src/base/ftsystem.c src/base/ftinit.c src/base/ftdebug.c src/base/ftbase.c src/base/ftbitmap.c src/base/ftmm.c
src/sfnt/sfnt.c src/truetype/truetype.c src/cff/cff.c src/psaux/psaux.c src/pshinter/pshinter.c src/psnames/psnames.c
src/smooth/smooth.c"
FT_FLAGS="-DFT2_BUILD_LIBRARY -DFT_CONFIG_MODULES_H=<ft_modules.h> -DFT_CONFIG_OPTIONS_H=<ft_options.h> -I$native -Iinclude"

# ---- The new copies, made beside the old ones and then swapped in.
new="$work/new"
mkdir -p "$new/harfbuzz/src" "$new/freetype" "$new/vulkan"

# HarfBuzz: harfbuzz.cc (the amalgamation), what it includes, and the public headers.
deps "$hb/src" "$CXX" -std=c++11 -DHAVE_PTHREAD harfbuzz.cc | copy_closure "$hb/src" "$new/harfbuzz/src"
(cd "$hb/src" && ls hb*.h) | copy_closure "$hb/src" "$new/harfbuzz/src"
cp "$hb/COPYING" "$hb/AUTHORS" "$new/harfbuzz/"

# The amalgamation cut into four runs of its list of files, of about the same size in bytes,
# which compile in parallel. Neighbouring files share templates, which is why a part is a run
# of the list: dealing the files out by their compile times made the parts slower in total.
# With gcc at -O0 on four cores the parts take 16 s where harfbuzz.cc takes 26 s.
mkdir -p "$new/harfbuzz/parts"
files=$(sed -n 's/^#include "\(.*\.cc\)"$/\1/p' "$hb/src/harfbuzz.cc")
total=0
for f in $files; do total=$((total + $(wc -c < "$hb/src/$f"))); done
part=1
sum=0
for f in $files; do
    out="$new/harfbuzz/parts/harfbuzz-$part.cc"
    if [ ! -f "$out" ]; then
        printf '/* Part %s of harfbuzz.cc, made by compiler/third_party/update.sh. */\n' "$part" > "$out"
    fi
    printf '#include "../src/%s"\n' "$f" >> "$out"
    sum=$((sum + $(wc -c < "$hb/src/$f")))
    if [ "$part" -lt 4 ] && [ "$sum" -ge $((total * part / 4)) ]; then
        part=$((part + 1))
    fi
done

# FreeType: the module sources std font builds, what they include, the whole public include
# folder, and the licences.
# shellcheck disable=SC2086
deps "$ft" "$CC" $FT_FLAGS $FT_SOURCES | copy_closure "$ft" "$new/freetype"
cp -R "$ft/include" "$new/freetype/"
mkdir -p "$new/freetype/docs"
cp "$ft/LICENSE.TXT" "$new/freetype/"
cp "$ft/docs/FTL.TXT" "$ft/docs/GPLv2.TXT" "$new/freetype/docs/"

# A check that the copies are complete: every part and module compiles from them alone.
for p in "$new"/harfbuzz/parts/*.cc; do
    "$CXX" -std=c++11 -fsyntax-only -DHAVE_PTHREAD -fno-exceptions -fno-rtti "$p"
done
for f in $FT_SOURCES; do
    # shellcheck disable=SC2086
    (cd "$new/freetype" && "$CC" -fsyntax-only $FT_FLAGS "$f")
done
# Vulkan: the C headers gpu.c includes (vulkan_core.h, with the video codecs' it includes)
# and the licences.
(cd "$vk/include" && "$CC" -MM -MT x -I. -DVK_NO_PROTOTYPES -x c vulkan/vulkan_core.h) | tr ' \\' '\n\n' | sed -e '/^$/d' -e '/^x:$/d' -e 's#^\./##' | grep -v '^/' | sort -u | copy_closure "$vk/include" "$new/vulkan/include"
cp "$vk/LICENSE.md" "$new/vulkan/"
mkdir -p "$new/vulkan/LICENSES"
cp "$vk/LICENSES/Apache-2.0.txt" "$new/vulkan/LICENSES/"
"$CC" -fsyntax-only -I"$new/vulkan/include" -I"$native" "$native/gpu.c"
"$CC" -fsyntax-only -I"$new/harfbuzz/src" -I"$new/freetype/include" -I"$native" -DFT_CONFIG_MODULES_H="<ft_modules.h>" -DFT_CONFIG_OPTIONS_H="<ft_options.h>" "$native/font.c"

rm -rf "$here/harfbuzz" "$here/freetype" "$here/vulkan"
mv "$new/harfbuzz" "$here/harfbuzz"
mv "$new/freetype" "$here/freetype"
mv "$new/vulkan" "$here/vulkan"
echo "HarfBuzz $HARFBUZZ_VERSION: $(find "$here/harfbuzz" -type f | wc -l | tr -d ' ') files, $(du -sk "$here/harfbuzz" | cut -f 1) KB"
echo "FreeType $FREETYPE_VERSION: $(find "$here/freetype" -type f | wc -l | tr -d ' ') files, $(du -sk "$here/freetype" | cut -f 1) KB"
echo "Vulkan-Headers $VULKAN_HEADERS_TAG: $(find "$here/vulkan" -type f | wc -l | tr -d ' ') files, $(du -sk "$here/vulkan" | cut -f 1) KB"
