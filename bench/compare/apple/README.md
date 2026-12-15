# The list app on macOS and iOS

The same app as [../README.md](../README.md) (a header "10,000 rows" over a lazy list of
10,000 rows, a bold "Row N" over a gray "Item number N of 10000", 52 points tall; on macOS a
400x700 window titled "List"), built with Apple's own toolkits and the cross-platform ones,
launched over and over on one Mac and on the iOS Simulator, measured the same way.

**First run** (2026-12-15, Apple M5 Max, macOS 27.2, Xcode 27.2), 10 warm launches each,
medians; [out/apple-results.json](../out/apple-results.json):

| macOS | launch ms | footprint MB | .app MB |
|---|---|---|---|
| Uni | 84 | 209.0 | 3.89 |
| AppKit | 102 | 16.0 | 0.08 |
| SwiftUI | 131 | 24.0 | 0.09 |
| Flutter | 141 | 57.5 | 38.94 |
| Electron | 211 | 100.0 (4 processes) | 263.54 |

| iOS Simulator (iPhone 17 Pro, iOS 26.5) | launch ms | footprint MB | .app MB |
|---|---|---|---|
| Uni | 607 | 20.5 | 3.66 |
| UIKit | 657 | 20.0 | 0.10 |
| React Native | 659 | 54.0 | 18.43 |
| SwiftUI | 702 | 25.0 | 0.12 |

How this run differs from the method below, and why:

- **Every launch is timed by the app's own `FIRST_FRAME`** (method `log`), on macOS too: the
  terminal it ran in had no Screen Recording permission, so pixelwatch could not watch windows,
  and `run_apple.py` now falls back to the log (or takes `--log`). Uni's hosts print the line
  when `UNI_UI_FIRST_FRAME=1`, which every launch is given; it comes once the first frame is
  presented. For the screen-watched numbers, allow Screen Recording and run again.
- **The Mac's screen was locked** during the macOS runs (an unattended overnight run). Windows
  then draw but are not shown, which can change both time and memory: take the macOS numbers as
  provisional until a run with the screen unlocked.
- **Uni's 209 MB on macOS is a spike at launch**, measured by hand after the run: `footprint`
  shows 177 MB of graphics memory the process owns ("Owned physical footprint (unmapped)
  (graphics)") for its first two seconds, which the driver then marks reclaimable, leaving 31 MB
  (32 MB at 6 s). The harness samples 1 s after the first frame, inside the spike. What Uni's
  Metal renderer allocates at launch is to be found and cut; on iOS, Uni's is 20.5 MB. **Tauri is missing for the same reason:** WebKit holds back
  `requestAnimationFrame` for a page no one can see, and its `FIRST_FRAME` waits for two.
- **No macOS screenshots** (they need the same permission); the iOS ones are in
  [out/](../out/). Screen recordings of each iOS app's launch, from `simctl io recordVideo`, are in
  [out/recordings/](../out/recordings/); the Mac's screen could not be recorded.
- Flutter on iOS is left out, as below (debug only on the simulator); there is no iPhone 16 on
  this Mac, so the iPhone 17 Pro stands in.

| Entry | macOS | iOS | Sources | List |
|---|---|---|---|---|
| `uni` | yes | once the UIKit host (slice I4) is built | [uni/main.uni](uni/main.uni) | `ListView`, Uni's renderer on Metal |
| `swiftui` | yes | yes | [native/Sources/ListSwiftUI](native/Sources/ListSwiftUI/ListSwiftUI.swift) (one source) | `List`, `.plain` |
| `appkit` | yes | | [native/Sources/ListAppKit](native/Sources/ListAppKit/ListAppKit.swift) | view-based `NSTableView` |
| `uikit` | | yes | [native/iOS/ListUIKit](native/iOS/ListUIKit/ListUIKit.swift) | `UITableView`, subtitle cells |
| `electron` | yes | | [../electron/app](../electron/app) (as on Linux) | DOM, virtualized by hand |
| `tauri` | yes | | [../tauri](../tauri) (as on Linux) | the same page in WKWebView |
| `flutter` | yes | device only (see caveats) | [../flutter/lib/main.dart](../flutter/lib/main.dart) | `ListView.builder` |
| `rn` | | yes | [rn/App.tsx](rn/App.tsx) | `FlatList` with `getItemLayout` |

How each is built and launched is data, in [entries.json](entries.json).

## Prerequisites

A Mac with Apple silicon (an Intel Mac works: the scripts pick x86_64 there), macOS 14 or later.

```
xcode-select -p                         # Xcode (not only the Command Line Tools): /Applications/Xcode.app/...
sudo xcode-select -s /Applications/Xcode.app    # if it is not
xcodebuild -downloadPlatform iOS        # the iOS Simulator runtime, if Xcode has none
brew install xcodegen cocoapods node    # XcodeGen for the iOS project; CocoaPods and node for React Native
brew install --cask flutter             # or any Flutter SDK on PATH
curl https://sh.rustup.rs -sSf | sh     # Rust, for Tauri and for Uni's compiler
```

React Native's template also runs `bundle install` (Ruby's bundler, with the system Ruby or
Homebrew's). Then:

- **Screen Recording.** The harness watches windows' pixels: allow the terminal it runs in under
  System Settings > Privacy & Security > Screen & System Audio Recording, and reopen the terminal.
  `apple/pixelwatch --check` says whether it may. macOS 15 asks again from time to time; allow it.
- **Light appearance** (System Settings > Appearance), so that the screenshots match. Watching
  works in either.
- Plugged in, Low Power Mode off, other apps closed (Safari and Mail especially: WebKit processes
  that start during a run are counted to Tauri).

Uni's compiler, from the repository's root:

```
cd compiler && cargo build --release && cd ..
```

## Building

From the repository's root (`B=bench/compare`). `run_apple.py --build` runs the same commands
(the `build` of each entry in entries.json), except the one-time steps (Flutter's `create`, the
React Native project).

macOS:

```
B=bench/compare
# Uni: List.app, from uni/uni.toml's [app]
(cd $B/apple/uni && ../../../../compiler/target/release/uni build --release --app main.uni -o List.app)
# SwiftUI and AppKit: SwiftPM release builds, wrapped in minimal bundles by bundle.sh
(cd $B/apple/native && swift build -c release --product ListSwiftUI && sh ../bundle.sh .build/release/ListSwiftUI build/macos/SwiftUI.app dev.uni.bench.swiftui)
(cd $B/apple/native && swift build -c release --product ListAppKit && sh ../bundle.sh .build/release/ListAppKit build/macos/AppKit.app dev.uni.bench.appkit)
# Electron (out/List-darwin-arm64/List.app) and Tauri (src-tauri/target/release/bundle/macos/List.app)
(cd $B/electron && npm ci --no-audit --no-fund && npm run build:mac)
(cd $B/tauri && npm ci --no-audit --no-fund && npm run build:mac)
# Flutter: once, add the macOS and iOS runners and give the window its size; then build
(cd $B/flutter && flutter create --org dev.uni.bench --platforms=macos,ios . && rm -rf test \
   && cp ../apple/flutter/MainFlutterWindow.swift macos/Runner/MainFlutterWindow.swift)
(cd $B/flutter && flutter build macos --release)       # build/macos/Build/Products/Release/list.app
```

`build:mac` is in each `package.json` beside the Linux `build`; Tauri's bundle settings for macOS
are in [tauri.macos.conf.json](../tauri/src-tauri/tauri.macos.conf.json), which Tauri merges on a
Mac. The macOS and iOS runners that `flutter create` adds may be committed once they build.

iOS Simulator:

```
B=bench/compare
# SwiftUI and UIKit: XcodeGen makes ListBench.xcodeproj from native/project.yml
(cd $B/apple/native && xcodegen generate \
   && xcodebuild -project ListBench.xcodeproj -target SwiftUIList -configuration Release -sdk iphonesimulator ARCHS=$(uname -m) CODE_SIGNING_ALLOWED=NO build \
   && xcodebuild -project ListBench.xcodeproj -target UIKitList -configuration Release -sdk iphonesimulator ARCHS=$(uname -m) CODE_SIGNING_ALLOWED=NO build)
# React Native: a fresh app, its App.tsx replaced, then patched (patch_ios.py says what it changes)
cd $B/apple/rn
npx @react-native-community/cli@latest init ListRN --skip-git-init --install-pods false
cp App.tsx ListRN/App.tsx
(cd ListRN && npm install react-native-safe-area-context)
python3 -I patch_ios.py ListRN
(cd ListRN && bundle install && cd ios && bundle exec pod install)
(cd ListRN && xcodebuild -workspace ios/ListRN.xcworkspace -scheme ListRN -configuration Release -sdk iphonesimulator \
   -derivedDataPath ios/build ARCHS=$(uname -m) CODE_SIGNING_ALLOWED=NO build)
cd -
```

The apps land in `native/build/Release-iphonesimulator/{SwiftUIList,UIKitList}.app` and
`rn/ListRN/ios/build/Build/Products/Release-iphonesimulator/ListRN.app`.

**Uni on iOS** needs two things this branch does not have yet: the compiler's iOS targets
(`origin/claude/ios-targets`, slice I2) and the UIKit host (slice I4). Once both are merged into
this branch and the compiler rebuilt, [uni/make_ios_app.sh](uni/make_ios_app.sh) builds the
program for the simulator (`uni build --release --target aarch64-apple-ios-sim`) and wraps it in
`uni/build-ios/List.app` by hand, until `uni build --app` packages for iOS (slice I5). Its
Info.plist may need what the I4 host expects (a scene delegate class, say). Uni prints no
`FIRST_FRAME`: it is timed by watching the screen (below), so compare it with `--screen`.

## Running

```
python3 -I bench/compare/apple/run_apple.py macos                          # all macOS entries, 10 runs each
python3 -I bench/compare/apple/run_apple.py macos --only uni,appkit --runs 3   # a quick look
python3 -I bench/compare/apple/run_apple.py ios --device "iPhone 16"       # swiftui, uikit, rn
python3 -I bench/compare/apple/run_apple.py ios --screen --only uni,swiftui,uikit,rn   # once Uni runs on iOS
```

`xcrun simctl list devices available` names the simulators. Each run prints a table and
merges its platform's results into `out/apple-results.json` (each result has a `platform`; the
rest is the shape of `out/results.json`, plus `method`, `first_frame_ms` and `footprint_mb`), with
screenshots in `out/macos-<name>.png` and `out/ios-<name>.png`.

### What is measured

- **launch_ms**, on macOS: from just before the app's executable (inside its .app) is started to
  the moment its window shows the list's rows. Every app is timed this way, by
  [pixelwatch.swift](pixelwatch.swift), which the harness builds on first use (`xcrun swiftc -O`):
  given the app's pid, it polls the window server every 4 ms for that process's window, captures
  it at 1x and looks at its lower two thirds (below the title bar and the header) for a flat
  background covering at least half of it with at least four bands of text in it. This is the
  macOS counterpart of [../pixelwait.c](../pixelwait.c). **Why the screen and not each app's own
  report:** Uni's macOS host has no hook that says a frame was presented (its `ui.run` prints
  nothing), and the native toolkits have no common one either; the window server's pixels are
  the same thing for all of them. The native apps still print `FIRST_FRAME` (two turns of the main
  queue after the window is shown), Electron and Tauri as on Linux, Flutter after its first frame:
  that time is kept as `first_frame_ms`, beside it, not compared.
- **launch_ms**, on iOS: from just before `xcrun simctl launch --console-pty
  --terminate-running-process` to the line `FIRST_FRAME` in the app's output (method `log`):
  - SwiftUI and UIKit: at the first tick of a display link added when the list appears (`onAppear`,
    `viewWillAppear`), which the main thread reaches only after committing the frame with the rows
    ([FirstFrame.swift](native/Sources/Bench/FirstFrame.swift));
  - React Native: `requestAnimationFrame` after the first render's effect, logged by JS and
    written to stdout by the hook `patch_ios.py` adds to AppDelegate.swift;
  - Flutter: its post-frame callback, as on Linux.
  With `--screen` (and always for an entry with `"signal": "screen"`, Uni's), pixelwatch watches
  the Simulator's device window instead (method `screen`), comparing with the home screen it showed
  before the launch; then every app is timed the same way, and `first_frame_ms` keeps the reports.
  For that, the Simulator's window has to be on screen (the harness opens it), not minimised.
- **footprint_mb**: 1 s after the first frame, the physical footprint (`footprint -p`, else
  `vmmap -summary`; what Activity Monitor calls Memory) of the app's processes, summed: on macOS
  its process tree (Electron's helpers) and the WebKit processes that appeared while it ran
  (WKWebView's are launchd's children, not the app's); on iOS the app's process, which on the
  simulator is a Mac process. **rss_mb** is the same with `ps`'s RSS. Median over the runs.
- **size_mb**: bytes of the files in the `.app` (as ../run.py counts), and `du_mb` from `du -sk`.
- Each entry is launched once to warm up, then the runs go round-robin, as on Linux.

## What is least certain

Written without a Mac, so expect to fix:

- `pixelwatch.swift`: never compiled. It calls `CGWindowListCreateImage` through `dlsym`, since
  the macOS 15 SDK makes it unavailable to Swift; if the detection misjudges a window, `pixelwatch
  --pid <pid> --probe --save /tmp/look.png` prints what it sees (`--min-text`, `--min-bands` and
  `--top` etc. tune it, per entry with `"watch": [...]` in entries.json).
- The Swift apps (never compiled): actor isolation under the installed Swift (they are Swift 5
  mode: tools-version 5.9, `SWIFT_VERSION: 5.0`), and that SwiftPM's executables open their
  windows from a hand-made bundle.
- `footprint`'s output format (the harness reads `Footprint: N MB`, else vmmap's `Physical
  footprint:`).
- `simctl launch --console-pty` with its output in a pipe (`--console pipe` uses `--console`
  instead), and the pid on its first line (`<bundle id>: <pid>`; else `pgrep`).
- React Native: the template's flags and files move between versions. `patch_ios.py` expects a
  Swift AppDelegate with `didFinishLaunchingWithOptions`; the hook relies on `RCTSetLogFunction`
  being visible from Swift and on release builds still passing `console.log` to it.
- Electron: if the packaged app is killed at launch (no valid signature on Apple silicon), sign it
  ad hoc: `codesign --force --deep --sign - $B/electron/out/List-darwin-*/List.app`.
- Tauri: if bundling wants an `.icns`, `npx tauri icon src-tauri/icons/icon.png` makes one.

## Caveats

- **A simulator is not a phone.** It runs on the Mac's CPU and GPU, with the simulator runtime's
  frameworks; its times and memory are not an iPhone's, and not by the same factor for each app.
  The time includes `simctl` starting and asking the simulator to launch the app (the same for all).
- **Flutter has no release mode on the simulator** (only debug, which runs Dart in a JIT with
  assertions): the iOS `flutter` entry is a debug build and is off unless `--only` names it. Measure
  Flutter on a device.
- **What you ship.** SwiftUI, AppKit and UIKit come with the system, so their apps are a few
  hundred KB; Tauri uses the system's WebKit; Uni's binary carries its own renderer and uses the
  system's AppKit, Metal and CoreText. Flutter's macOS release is a universal binary (arm64 and
  x86_64); the other macOS builds are for this Mac's architecture only, and the iOS ones for the
  simulator's.
- **Screen watching** costs a capture every few ms, the same for each app, and sees the window
  server's copy of the window, which reaches the display at its next refresh (8 or 16 ms).
- **Warm starts**, as on Linux: the first launch after a build is slower (the system checks the
  new binary), which the warm-up absorbs.
- **Window placement**: each app places its window where it likes; pixelwatch finds it by its pid.

## On a device (optional, by hand)

The harness drives the simulator only. On an iPhone with Developer Mode on (Xcode 15+):

```
xcrun devicectl list devices
# build with -sdk iphoneos and a signing team instead of CODE_SIGNING_ALLOWED=NO, e.g.
xcodebuild -project ListBench.xcodeproj -target UIKitList -configuration Release -sdk iphoneos DEVELOPMENT_TEAM=<team> -allowProvisioningUpdates build
xcrun devicectl device install app --device <device id> build/Release-iphoneos/UIKitList.app
xcrun devicectl device process launch --device <device id> --terminate-existing --console dev.uni.bench.uikit
```

`--console` (newer Xcodes) shows the app's output, `FIRST_FRAME` among it; Flutter's release
build (`flutter build ios --release`) and React Native's (`-sdk iphoneos`) go the same way.

## Into the video

[../video/apple_data.py](../video/apple_data.py) writes the reel's data file for one platform
from `out/apple-results.json` (Uni first; the launch median, the median footprint, the .app's
size, the screenshot; the platform's heading, the cards' titles and notes), and
[../video/reel.uni](../video/reel.uni) renders each platform's reel; ffmpeg joins them into one
with a Linux, a macOS and an iOS section:

```
cd bench/compare/video
../../../compiler/target/release/uni build --release reel.uni -o reel
python3 -I apple_data.py macos > data-macos.txt
python3 -I apple_data.py ios > data-ios.txt
for s in linux:data.txt macos:data-macos.txt ios:data-ios.txt; do
  n=${s%%:*}; mkdir -p frames-$n
  ./reel ${s#*:} frames-$n
  ffmpeg -y -framerate 30 -i frames-$n/f%d.png -c:v libx264 -crf 18 -pix_fmt yuv420p reel-$n.mp4
done
printf "file 'reel-linux.mp4'\nfile 'reel-macos.mp4'\nfile 'reel-ios.mp4'\n" > reels.txt
ffmpeg -y -f concat -safe 0 -i reels.txt -c copy reel-all.mp4
```

`./reel data.txt frames 10` renders every tenth frame only, to look the cards over. The reel
draws with the GPU (Metal on a Mac, Vulkan on Linux); the results and screenshots can be copied
to a Linux machine and rendered there.
