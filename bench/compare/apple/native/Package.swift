// swift-tools-version:5.9
// The macOS builds of the native list apps, from the command line:
//
//     swift build -c release --product ListSwiftUI     # .build/release/ListSwiftUI
//     swift build -c release --product ListAppKit      # .build/release/ListAppKit
//
// ../bundle.sh wraps each into an .app. The iOS apps (SwiftUI's, from the same source, and
// UIKit's) are built from project.yml with XcodeGen.
import PackageDescription

let package = Package(
    name: "ListBench",
    platforms: [.macOS(.v13)],
    targets: [
        .target(name: "Bench"),
        .executableTarget(name: "ListSwiftUI", dependencies: ["Bench"]),
        .executableTarget(name: "ListAppKit", dependencies: ["Bench"]),
    ]
)
