// swift-tools-version: 6.2
// The probe for One: Bench.swift (a PeachModule) over BenchProbe.swift, which setup.sh copies
// from ../../../probe-swift/ (a Swift package's sources stay inside its folder).
import PackageDescription

let package = Package(
  name: "BenchProbe",
  platforms: [.iOS(.v17)],
  targets: [
    .executableTarget(name: "BenchProbe", path: ".", swiftSettings: [.swiftLanguageMode(.v5)]),
  ]
)
