#!/usr/bin/env bash
# Install what bench/compare needs: system packages, the Flutter SDK, and the npm packages of
# the Electron and Tauri apps. Idempotent: safe to run again. Linux x86_64 (Ubuntu 24.04).
#
#   bash bench/compare/setup.sh
#
# The SDK goes to bench/compare/.sdk/ (ignored by git); override with SDK_DIR=...
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
SDK_DIR="${SDK_DIR:-$here/.sdk}"
FLUTTER_VERSION="${FLUTTER_VERSION:-3.50.3}"
sudo=""; [ "$(id -u)" = 0 ] || sudo="sudo"

pkgs=(
  xvfb x11-utils libx11-dev imagemagick mesa-utils libgl1-mesa-dri
  libxext-dev libxdamage-dev libxfixes-dev libxtst-dev ffmpeg   # framewatch, clips
  mesa-vulkan-drivers libvulkan1                 # uni (lavapipe)
  build-essential clang cmake ninja-build pkg-config curl xz-utils unzip git file
  libgtk-4-dev                                   # gtk
  libgtk-3-dev liblzma-dev libstdc++-12-dev      # flutter
  libwebkit2gtk-4.1-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev \
  libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev   # tauri
  libnss3 libatk-bridge2.0-0 libdrm2 libgbm1 libasound2t64 libxkbcommon0 libxss1  # electron
)
missing=()
for p in "${pkgs[@]}"; do dpkg -s "$p" >/dev/null 2>&1 || missing+=("$p"); done
if [ ${#missing[@]} -gt 0 ]; then
  $sudo apt-get update
  DEBIAN_FRONTEND=noninteractive $sudo apt-get install -y --no-install-recommends "${missing[@]}"
fi

# Rust (for Tauri) is expected from rustup; node 20+ and npm for Electron and Tauri's CLI.
command -v cargo >/dev/null || { echo "install Rust with rustup first" >&2; exit 1; }
command -v npm >/dev/null || { echo "install node 20+ and npm first" >&2; exit 1; }

# Flutter stable SDK from the release tarball.
mkdir -p "$SDK_DIR"
if [ ! -x "$SDK_DIR/flutter/bin/flutter" ]; then
  tgz="$SDK_DIR/flutter_linux_${FLUTTER_VERSION}-stable.tar.xz"
  curl -fL --retry 3 -o "$tgz" \
    "https://storage.googleapis.com/flutter_infra_release/releases/stable/linux/flutter_linux_${FLUTTER_VERSION}-stable.tar.xz"
  tar -C "$SDK_DIR" -xf "$tgz"
  rm -f "$tgz"
fi
git config --global --add safe.directory "$SDK_DIR/flutter" 2>/dev/null || true
"$SDK_DIR/flutter/bin/flutter" --disable-analytics >/dev/null 2>&1 || true
"$SDK_DIR/flutter/bin/flutter" config --no-analytics --enable-linux-desktop >/dev/null
"$SDK_DIR/flutter/bin/flutter" precache --linux

(cd "$here/web" && npm ci --no-audit --no-fund && npm run build)   # CodeMirror for the doc mode
(cd "$here/electron" && npm ci --no-audit --no-fund)
(cd "$here/tauri" && npm ci --no-audit --no-fund)
echo "setup done"
