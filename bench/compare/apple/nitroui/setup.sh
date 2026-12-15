#!/bin/sh
# Makes the NitroUI app here (../README.md, "NitroUI"): a fresh app from NitroUI's starter, a
# local Nitro module "Bench" holding the Swift probe, and this folder's App.tsx. Run from
# bench/compare/apple/nitroui; safe to run again.
set -eu
cd "$(dirname "$0")"
if [ ! -d BenchNitro ]; then
  bunx create-nitro-ui@latest BenchNitro
fi
cd BenchNitro
if [ ! -d Modules/Bench ]; then
  bun run nitro-ui module Bench
fi
cp ../Bench/Bench.nitro.ts Modules/Bench/src/Bench.nitro.ts
# The module's scaffold has an example implementation named after the module: ours replaces it.
rm -f Modules/Bench/ios/HybridBench.swift
cp ../Bench/HybridBench.swift ../../probe-swift/BenchProbe.swift Modules/Bench/ios/
# Android is not measured; its implementation only has to match the spec.
cp ../Bench/HybridBench.kt Modules/Bench/android/src/main/java/com/margelo/nitro/app/bench/HybridBench.kt
cp ../../js/benchCore.ts src/benchCore.ts
cp ../App.tsx src/App.tsx
bun run nitro-ui prepare
echo "BenchNitro is ready: bun run ios --release (../README.md)"
