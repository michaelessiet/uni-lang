#!/bin/sh
# Copies the shared sources into this app (a Swift package and One's bundler take files from
# inside the project only): the Swift probe and the JavaScript apps' data and scripts.
set -eu
cd "$(dirname "$0")"
cp ../probe-swift/BenchProbe.swift native/BenchProbe/BenchProbe.swift
cp ../js/benchCore.ts components/benchCore.ts
echo "copied the probe and benchCore.ts"
