// swift-tools-version:5.9
// The macOS builds of the native apps (SwiftUI's and AppKit's), from the command line, here in
// bench/compare/apple:
//
//     swift build -c release --product BenchSwiftUI     # .build/release/BenchSwiftUI
//     swift build -c release --product BenchAppKit      # .build/release/BenchAppKit
//
// bundle.sh wraps each into an .app. The iOS apps (SwiftUI's, from the same source, and UIKit's)
// are built from native/project.yml with XcodeGen. Every app links the probe (probe/).
import PackageDescription

let package = Package(
    name: "Bench",
    platforms: [.macOS(.v14)],
    targets: [
        .target(name: "BenchProbe", path: "probe", sources: ["bench_probe.m"], publicHeadersPath: ".",
                linkerSettings: [.linkedFramework("QuartzCore"), .linkedFramework("Metal"), .linkedFramework("AppKit")]),
        .target(name: "Bench", dependencies: ["BenchProbe"], path: "native/Sources/Bench"),
        .executableTarget(name: "BenchSwiftUI", dependencies: ["Bench", "BenchProbe"], path: "native/Sources/BenchSwiftUI"),
        .executableTarget(name: "BenchAppKit", dependencies: ["Bench", "BenchProbe"], path: "native/Sources/BenchAppKit"),
    ]
)
