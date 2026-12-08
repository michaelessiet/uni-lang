#!/bin/sh
# Installs the Uni compiler from a release on GitHub.
#
#   curl -fsSL https://raw.githubusercontent.com/michaelessiet/uni-lang/main/install.sh | sh
#
# Settings, all optional:
#
#   UNI_VERSION       the version to install, such as 0.1.0; the latest release by default
#   UNI_INSTALL_DIR   where to put `uni`; ~/.uni/bin by default
#   UNI_DOWNLOAD_URL  the folder that holds the release archives, in place of GitHub's;
#                     needs UNI_VERSION. A file:// URL works, for testing this script
#
# Linux and macOS, on x86_64 and arm64. Uni needs a C compiler to build programs; this
# script says so if it finds none.

set -eu

REPO="michaelessiet/uni-lang"

say() {
    printf 'uni: %s\n' "$*"
}

warn() {
    printf 'uni: warning: %s\n' "$*" >&2
}

fail() {
    printf 'uni: error: %s\n' "$*" >&2
    exit 1
}

has() {
    command -v "$1" > /dev/null 2>&1
}

# fetch URL FILE: whether the download worked
fetch() {
    if has curl; then
        curl -fsSL --proto-redir '=https' -o "$2" "$1"
    elif has wget; then
        wget -q -O "$2" "$1"
    else
        fail "curl or wget is needed to download Uni"
    fi
}

# download URL FILE
download() {
    fetch "$1" "$2" || fail "cannot download $1"
}

# sha256 FILE: the file's SHA-256 in hexadecimal
sha256() {
    if has sha256sum; then
        sha256sum "$1" | cut -d ' ' -f 1
    elif has shasum; then
        shasum -a 256 "$1" | cut -d ' ' -f 1
    elif has openssl; then
        openssl dgst -sha256 "$1" | sed 's/.*= *//'
    else
        fail "sha256sum, shasum or openssl is needed to check the download"
    fi
}

target() {
    os=$(uname -s)
    arch=$(uname -m)
    case "$os" in
        Linux) os=linux ;;
        Darwin) os=macos ;;
        MINGW* | MSYS* | CYGWIN* | Windows_NT)
            fail "Windows is not supported yet. Uni works in WSL: run this script there" ;;
        *) fail "there is no release for $os; build Uni from source (see the README)" ;;
    esac
    case "$arch" in
        x86_64 | amd64) arch=x86_64 ;;
        aarch64 | arm64)
            if [ "$os" = macos ]; then arch=arm64; else arch=aarch64; fi ;;
        *) fail "there is no release for $arch; build Uni from source (see the README)" ;;
    esac
    # A shell running under Rosetta reports x86_64 on an arm64 Mac.
    if [ "$os" = macos ] && [ "$arch" = x86_64 ] &&
        [ "$(sysctl -n sysctl.proc_translated 2> /dev/null || echo 0)" = 1 ]; then
        arch=arm64
    fi
    echo "$os-$arch"
}

latest_version() {
    # GitHub answers 404 where no release has been published.
    fetch "https://api.github.com/repos/$REPO/releases/latest" "$1/latest.json" 2> /dev/null ||
        fail "cannot find the latest release: none is published yet, or GitHub cannot be reached.
  The releases are at https://github.com/$REPO/releases; set UNI_VERSION to one of them,
  or build Uni from source (see the README)"
    sed -n 's/.*"tag_name": *"v\{0,1\}\([^"]*\)".*/\1/p' "$1/latest.json" | head -n 1
}

check_c_compiler() {
    cc_found=""
    for c in ${UNI_CC:-} clang cc gcc; do
        if has "$c"; then
            cc_found=$c
            break
        fi
    done
    if [ -z "$cc_found" ]; then
        warn "no C compiler found. Uni turns programs into C and needs clang, cc or gcc to build them."
        if [ "$(uname -s)" = Darwin ]; then
            warn "install one with: xcode-select --install"
        else
            warn "install one with your package manager, such as: sudo apt install clang"
        fi
    elif ! has clang; then
        say "found $cc_found. Importing C headers (import c \"header.h\") also needs clang."
    fi
}

main() {
    tmp=$(mktemp -d 2> /dev/null || mktemp -d -t uni-install)
    trap 'rm -rf "$tmp"' EXIT
    trap 'exit 1' INT TERM

    target=$(target)
    version=${UNI_VERSION:-}
    version=${version#v}
    if [ -z "$version" ]; then
        if [ -n "${UNI_DOWNLOAD_URL:-}" ]; then
            fail "UNI_DOWNLOAD_URL needs UNI_VERSION as well"
        fi
        version=$(latest_version "$tmp")
        [ -n "$version" ] || fail "cannot find the latest release; set UNI_VERSION"
    fi
    base=${UNI_DOWNLOAD_URL:-https://github.com/$REPO/releases/download/v$version}
    base=${base%/}
    dir=${UNI_INSTALL_DIR:-$HOME/.uni/bin}
    name="uni-$version-$target"

    say "downloading $name"
    fetch "$base/$name.tar.gz" "$tmp/$name.tar.gz" 2> /dev/null ||
        fail "cannot download $base/$name.tar.gz: is $version a release with an archive for $target?"
    download "$base/$name.tar.gz.sha256" "$tmp/$name.tar.gz.sha256"

    want=$(cut -d ' ' -f 1 < "$tmp/$name.tar.gz.sha256")
    got=$(sha256 "$tmp/$name.tar.gz")
    if [ -z "$want" ] || [ "$got" != "$want" ]; then
        fail "the download does not match its checksum (expected $want, got $got)"
    fi

    tar -xzf "$tmp/$name.tar.gz" -C "$tmp"
    [ -f "$tmp/$name/uni" ] || fail "the archive has no $name/uni"

    mkdir -p "$dir"
    # Copied beside the old one, then renamed, so a running `uni` is not disturbed.
    cp "$tmp/$name/uni" "$dir/uni.new"
    chmod 755 "$dir/uni.new"
    mv -f "$dir/uni.new" "$dir/uni"
    # The vendored C and C++ sources the standard library compiles (std font), where `uni`
    # looks for them: ../lib/uni/third_party from the folder it is in.
    if [ -d "$tmp/$name/third_party" ]; then
        lib="$dir/../lib/uni"
        mkdir -p "$lib"
        rm -rf "$lib/third_party.new"
        cp -R "$tmp/$name/third_party" "$lib/third_party.new"
        rm -rf "$lib/third_party"
        mv "$lib/third_party.new" "$lib/third_party"
    fi
    installed=$("$dir/uni" --version 2> /dev/null) || fail "$dir/uni was installed but does not run"
    say "installed $installed at $dir/uni"

    check_c_compiler

    case ":$PATH:" in
        *":$dir:"*) ;;
        *)
            say "add $dir to your PATH, for example in ~/.profile, ~/.bashrc or ~/.zshrc:"
            echo
            echo "    export PATH=\"$dir:\$PATH\""
            echo
            ;;
    esac
}

main "$@"
