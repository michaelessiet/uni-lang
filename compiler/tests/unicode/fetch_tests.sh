#!/bin/sh
# Fetches Unicode's conformance test files that compiler/tests/unicode.rs runs `std/unicode.uni`
# against, into compiler/target/unicode-tests-18.0.0 (or the folder given). They come from
# www.unicode.org, or from the unicodetools repository at a pinned commit when unicode.org cannot
# be reached, and each must have the SHA-256 below. Together they are about 18 MB, so they are
# not kept in the repository.
set -eu
version=18.0.0
here=$(cd "$(dirname "$0")" && pwd)
dest=${1:-"$here/../../target/unicode-tests-$version"}
primary="https://www.unicode.org/Public/$version/ucd"
mirror="https://raw.githubusercontent.com/unicode-org/unicodetools/013a5971c6dd7b2129a4048a58a0db38d289f2dd/unicodetools/data/ucd/$version"

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    else
        shasum -a 256 "$1" | cut -d ' ' -f 1
    fi
}

mkdir -p "$dest"
while read -r path sum; do
    name=$(basename "$path")
    if [ -f "$dest/$name" ] && [ "$(sha256 "$dest/$name")" = "$sum" ]; then
        continue
    fi
    ok=no
    for base in "$primary" "$mirror"; do
        if curl --silent --show-error --fail --location --retry 2 -o "$dest/$name.tmp" "$base/$path"; then
            if [ "$(sha256 "$dest/$name.tmp")" = "$sum" ]; then
                mv "$dest/$name.tmp" "$dest/$name"
                ok=yes
                break
            fi
            echo "$base/$path does not have the expected SHA-256" >&2
        fi
    done
    rm -f "$dest/$name.tmp"
    if [ "$ok" = no ]; then
        echo "cannot fetch $path" >&2
        exit 1
    fi
done <<EOF
auxiliary/GraphemeBreakTest.txt b0cf047ee94485bbdc846de2b902f5f8a815f6b674f9d04223cddadd91c9df31
auxiliary/WordBreakTest.txt 3dd70c071781276067c680d87303f60434adce7b067bd063194af374edad86a5
auxiliary/SentenceBreakTest.txt 84ca7516e7bd1203ab7e8d888ae77f0a0af0a254d10e09a2847000588848885c
auxiliary/LineBreakTest.txt fd9ff9eca411080085b41471bba79ae19d9db2e16924f9770b8509f1affd3f95
BidiTest.txt 9af2f882a4ab50912e388f069a673b94eacd82fa6d07d20a3ff7f3c759e905aa
BidiCharacterTest.txt 045b24d2c8ab066951bd32fe8c6b4de34647f72b5b1c7df0265f24ab53573e01
EOF
echo "Unicode $version conformance tests are at $dest"
