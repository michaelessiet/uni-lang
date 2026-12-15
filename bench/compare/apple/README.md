# The benchmark's apps on macOS and iOS

The same apps in every toolkit, built in release mode, measured from inside each app by one
shared probe, as One's reel measured its arms: process start (the kernel's `p_starttime`) to the
first frame shown, trigger to frame, the physical footprint, frames during scripted scrolls.
The spec is the one for every platform (Linux included); this folder is its Apple side.

**Earlier run, old method** (2026-12-15, Apple M5 Max, macOS 27.2; list only; macOS timed from
exec, iOS from `simctl launch`, to each app's `FIRST_FRAME`, which counted about 0.5 s of
`simctl` on iOS): macOS Uni 84 ms, AppKit 102, SwiftUI 131, Flutter 141, Electron 211; iOS
Simulator Uni 607, UIKit 657, React Native 659, SwiftUI 702. Superseded by the probe's numbers
below; `out/apple-results.json` keeps both shapes.

## The apps

One app per toolkit serves every mode. It takes the mode from `BENCH_MODE` (environment) or
the argument `--bench-mode <mode>`, runs the mode's script and prints `BENCH key=value` lines,
the last `BENCH done=1`.

| Mode | What | Measures (`BENCH ...`) |
|---|---|---|
| `list` | a header and 10,000 rows ("Row N" over "Item number N of 10000", 52 pt) | `first_frame_ms`, `footprint_mb` (1 s after), `list_scroll_*` (4 flings at ±24,000 pt/s, 1.5 s apart, slowing as iOS's do), `footprint_scrolled_mb` |
| `list_open` | an empty screen; the list opens 1 s later | `list_open_ms` (trigger to the list's first frame) |
| `chat` | WhatsApp-style: 10,000 seeded messages, green sent bubbles right, white received left, time and ticks, header (avatar, Alice, online), input bar; starts at the newest | `first_frame_ms`, `chat_scroll_*` (toward the top at 20,000 pt/s for 20 s, or to the top: `chat_scroll_reached_top`) |
| `chat_replay` | the chat; a message appended every 16 ms for 5 s, kept at the newest | `chat_replay_*`, `chat_replay_appended` |
| `grid` | 1,000 cells (a 40 pt square in a hue, a label), 5 columns | `grid_first_ms`, `restyle_ms` (every hue + 180°), `insert_ms` (100 cells at the start) |
| `doc` | a generated 2.4 MB source file in the toolkit's usual text view | `doc_open_ms` (the text is made first, untimed) |
| `balls` | N balls (radius 4–12 pt, seeded colours) bouncing, every ball moved every frame | `balls_<N>_fps` per second, `balls_max_n`: N starts at 500 and grows by 500 after two 1-s windows in a row at 57 fps or more; four windows at one N that do not, end it |
| `hot` | a label, `hot 0` | `hot_build_ns`, `hot_frame_ns` (realtime clock) when the label changes: hot reload |

A scroll's stats, `<name>_fps`, `_p50_ms`, `_p95_ms`, `_p99_ms`, `_max_ms`, `_over8`, `_over16`
(intervals over 8.3 and 16.7 ms), `_frames`, `_seconds`, `_cpu_pct` (process CPU over the span,
% of one core), `_hz` and `_method` (how frames were known). The data is the same everywhere
(Park–Miller generator: chat seed 42, balls seed 7; the words, times and colours of
[native/Sources/Bench/BenchData.swift](native/Sources/Bench/BenchData.swift)).

| Toolkit | macOS | iOS | Sources | How it is built |
|---|---|---|---|---|
| Uni | yes | yes | [uni/main.uni](uni/main.uni) | `ListView`, `Editor`, `Canvas`; Uni's renderer on Metal |
| SwiftUI | yes | yes | [native/Sources/BenchSwiftUI](native/Sources/BenchSwiftUI/BenchSwiftUI.swift) (one source) | `List`, `LazyVStack` chat, `LazyVGrid`, `TextEditor`, `TimelineView` + `Canvas` |
| AppKit | yes | | [native/Sources/BenchAppKit](native/Sources/BenchAppKit/BenchAppKit.swift) | `NSTableView`s, `NSTextView`, a CG-drawn view |
| UIKit | | yes | [native/iOS/BenchUIKit](native/iOS/BenchUIKit/BenchUIKit.swift) | `UITableView` (self-sizing chat), `UICollectionView`, `UITextView`, a CG-drawn view |
| React Native | | yes | [rn/App.tsx](rn/App.tsx) | `FlatList` (inverted chat, `numColumns` grid), `TextInput`, a `View` per ball |
| Flutter | yes | device | [flutter/lib/main.dart](flutter/lib/main.dart) | widgets library only: `ListView.builder`, `GridView`, `EditableText`, `CustomPaint` |
| One (v3) | | yes | [one/app/index.tsx](one/app/index.tsx) | `UI.VirtualList`, `UI.TextArea`, `div`s |
| NitroUI | | yes | [nitroui/App.tsx](nitroui/App.tsx) | `List` (UICollectionView), `TextInput`, `View`s |
| Electron, Tauri | list only, no probe | | [../electron](../electron), [../tauri](../tauri) | the Linux apps; off unless `--only` names them |

How each is built and launched is data, in [entries.json](entries.json).

## The probe

[probe/bench_probe.m](probe/bench_probe.m) ([bench_probe.h](probe/bench_probe.h) documents it),
linked into every app: SwiftUI and AppKit through SwiftPM ([Package.swift](Package.swift)),
SwiftUI and UIKit on iOS through XcodeGen's project ([native/project.yml](native/project.yml)),
Uni through `uni.toml`'s `[native]`, React Native as a local CocoaPod
([probe/BenchProbe.podspec](probe/BenchProbe.podspec)), Flutter as the plugin
[flutter/bench_probe](flutter/bench_probe). One and NitroUI take Swift sources only, so they get
[probe-swift/BenchProbe.swift](probe-swift/BenchProbe.swift), the same commands in Swift.

- Times since the process started are from `sysctl(KERN_PROC_PID)`'s `p_starttime`: dyld and
  everything before `main` count; `simctl`, `devicectl` and the harness do not.
- A frame is shown at the first display-link tick after the Core Animation commit of the
  run-loop turn that made it (UIKit, AppKit, SwiftUI, React Native, One, NitroUI), or, for Uni,
  which draws with Metal, at its drawable's `presentedTime` (the probe swizzles
  `-[CAMetalLayer nextDrawable]` to add the handler; Uni's sources are unchanged for this).
  Flutter draws on its own threads: its script says "ready" once the first frame is rasterized,
  and its scrolls' frames are FrameTiming's raster ends, handed to the probe for the same stats.
- Footprint is `task_info(TASK_VM_INFO).phys_footprint`, read by the app itself.
- Scrolls are driven natively on the largest `UIScrollView`/`NSScrollView` from a display
  link (a list drawn upside down, React Native's inverted chat, is handled), except Uni's and
  Flutter's, which scroll themselves with the same numbers: Uni by `UNI_UI_BENCH_SCROLL`
  (`fling:24000:4`, `speed:-20000:20`; compiler/std/ui/scrolling.uni), Flutter by `goBallistic`
  and a linear `animateTo`. Knobs: `BENCH_FLING_V`, `BENCH_FLINGS`, `BENCH_CHAT_SPEED`,
  `BENCH_CHAT_SECONDS`, `BENCH_REPLAY_SECONDS`, `BENCH_BALLS_START`, `BENCH_BALLS_STEP`.
- Every line also goes to the unified log (subsystem `dev.uni.bench`), for apps a dev tool
  starts (`flutter run`, Metro, `one dev`).

## Before running

- A Mac with Apple silicon, macOS 14 or later, Xcode (not only the Command Line Tools):
  `xcode-select -p`; `sudo xcode-select -s /Applications/Xcode.app` if needed;
  `xcodebuild -downloadPlatform iOS` for a simulator runtime.
- Tools: `brew install xcodegen cocoapods node ffmpeg`, `brew install --cask flutter`, Bun
  (`curl -fsSL https://bun.sh/install | bash`) for NitroUI, One's CLI
  (`curl -fsSL https://onestack.dev/install.sh | sh`), Rust for Uni's compiler, then
  `cd compiler && cargo build --release`.
- **Unlock the Mac's screen and keep it unlocked** (System Settings > Lock Screen: never; or
  `caffeinate -d` in another terminal). A locked screen changes windows' drawing and memory.
- **Screen Recording for the terminal** (System Settings > Privacy & Security > Screen & System
  Audio Recording: add Terminal or iTerm, then reopen it): needed for `--clips` on macOS and for
  pixelwatch. Light appearance; plugged in; Low Power Mode off; other apps closed.
- **An iPhone or iPad**, the target that counts: connected by cable, unlocked, trusted, Developer
  Mode on (Settings > Privacy & Security > Developer Mode), and paired with Xcode (open Xcode's
  Devices and Simulators window once). `xcrun devicectl list devices` must show it. Device builds
  are signed with your team: `export TEAM=<your 10-character team id>` (Xcode > Settings >
  Accounts). Keep the device unlocked, on power, with Low Power Mode off, during runs.

## Building

From the repository's root, `B=$PWD/bench/compare`. `run_apple.py --build` runs each entry's
`build` (or `build_device` with `--target device`) from entries.json; the one-time project steps
below come first.

macOS:

```
(cd $B/apple/uni && ../../../../compiler/target/release/uni build --release --app main.uni -o Bench.app)
(cd $B/apple && swift build -c release --product BenchSwiftUI && sh bundle.sh .build/release/BenchSwiftUI native/build/macos/SwiftUI.app dev.uni.bench.swiftui)
(cd $B/apple && swift build -c release --product BenchAppKit && sh bundle.sh .build/release/BenchAppKit native/build/macos/AppKit.app dev.uni.bench.appkit)
# Flutter, once: the runners, then the window's size (the probe comes in as a plugin)
(cd $B/apple/flutter && flutter create --platforms=ios,macos --org dev.uni --project-name bench . && rm -rf test && python3 -I patch_runner.py)
(cd $B/apple/flutter && flutter build macos --release)      # build/macos/Build/Products/Release/bench.app
```

iOS, the Simulator and a device:

```
# Uni
(cd $B/apple/uni && sh make_ios_app.sh)                     # build-ios/Bench.app (Simulator)
(cd $B/apple/uni && TEAM=$TEAM IDENTITY="Apple Development: <you> (<id>)" PROFILE=<a .mobileprovision for dev.uni.bench.uni or *> sh make_ios_app.sh device)
# SwiftUI and UIKit: XcodeGen makes Bench.xcodeproj
(cd $B/apple/native && xcodegen generate)
(cd $B/apple/native && for t in SwiftUIBench UIKitBench; do xcodebuild -project Bench.xcodeproj -target $t -configuration Release -sdk iphonesimulator ARCHS=$(uname -m) CODE_SIGNING_ALLOWED=NO build; done)
(cd $B/apple/native && for t in SwiftUIBench UIKitBench; do xcodebuild -project Bench.xcodeproj -target $t -configuration Release -sdk iphoneos -allowProvisioningUpdates DEVELOPMENT_TEAM=$TEAM CODE_SIGN_STYLE=Automatic build; done)
# React Native, once: a fresh app, patched (patch_ios.py says what it changes), then pods
cd $B/apple/rn
npx @react-native-community/cli@latest init BenchRN --skip-git-init --install-pods false
(cd BenchRN && npm install react-native-safe-area-context)
python3 -I patch_ios.py BenchRN
(cd BenchRN && bundle install && cd ios && bundle exec pod install)
cd BenchRN
xcodebuild -workspace ios/BenchRN.xcworkspace -scheme BenchRN -configuration Release -sdk iphonesimulator -derivedDataPath ios/build ARCHS=$(uname -m) CODE_SIGNING_ALLOWED=NO build
xcodebuild -workspace ios/BenchRN.xcworkspace -scheme BenchRN -configuration Release -sdk iphoneos -derivedDataPath ios/build-device -allowProvisioningUpdates DEVELOPMENT_TEAM=$TEAM CODE_SIGN_STYLE=Automatic build
cd $B/..
# Flutter (after the macOS steps' `flutter create`): release on a device only
(cd $B/apple/flutter && flutter build ios --release)         # build/ios/iphoneos/Runner.app, signed by Xcode's automatic signing:
#   open ios/Runner.xcworkspace once and pick your team under Signing & Capabilities
# One: copies the Swift probe and the shared script in, then One's own build
(cd $B/apple/one && sh setup.sh && bun install && one build --target ios-simulator --outdir ./build-ios-sim)
(cd $B/apple/one && one build --target ios --outdir ./build-ios-device)   # needs native.app.ios.teamId in one.config.ts, or --team-id
# NitroUI: a fresh app from its starter, the Bench module, App.tsx
(cd $B/apple/nitroui && sh setup.sh && cd BenchNitro && bun run ios --build-only --release)
#   device: open BenchNitro/ios/*.xcodeproj, set your team, Product > Archive or build for the device
```

## Running

```
A=bench/compare/apple/run_apple.py
python3 -I $A macos                                   # every macOS app, every mode, 5 runs
python3 -I $A macos --only uni,appkit --modes list,chat --runs 3
python3 -I $A ios --target device                     # the connected iPhone or iPad (the one that counts)
python3 -I $A ios --target device --device "My iPad"  # with several connected
python3 -I $A ios --target simulator --device "iPhone 17 Pro"   # the fallback, labelled SIMULATOR
python3 -I $A macos --cold --runs 5                   # cold: sudo -n purge before each launch (sudo -v first)
python3 -I $A macos --order fwd                       # fwd | rev | alternate (default)
python3 -I $A ios --target device --only uni,uikit,swiftui,rn --clips
python3 -I $A macos --only hot_reload                 # hot reload: Uni (uni dev), Flutter (flutter run)
python3 -I $A ios --only hot_reload                   # RN, Flutter, One, NitroUI on the Simulator (labelled)
```

- `--only` takes entry names, modes and `hot_reload` together; `--modes` lists modes.
- **Cold on iOS** cannot be had from the Mac: reboot the device, wait a minute after unlocking,
  then `python3 -I $A ios --target device --cold --runs 1 --only <one app> --modes list`; repeat
  per app. Without `--cold` every run is a relaunch (one warm-up first).
- **Clips** (`--clips`): each app's first run of each mode, in `out/clips/`: `screencapture -v`
  on macOS (the whole screen; needs Screen Recording), `simctl io recordVideo` on the
  Simulator. A device's screen is recorded with QuickTime Player (File > New Movie Recording,
  choose the iPhone as the camera) while the harness runs.
- Results: `out/apple-results.json`, merged by (platform, target, name): `modes.<mode>.median`
  and `.runs` hold every BENCH value; the headline ones are also flat (`list_scroll_fps`,
  `grid_first_ms`, `balls_max_n`, `hot_reload_ms`, ...), and the older fields (`launch_ms`,
  `launch_median_ms`, `footprint_mb`, `size_mb`, ...) are filled from the list mode.

### Hot reload

The harness starts the app's dev mode, waits for its first frame, then rewrites the source's
`HOT_LABEL` line (`hot 1`, `hot 2`, alternating), writes and fsyncs it, and takes the realtime
clock; the app prints `BENCH hot_frame_ns=` at the first frame that shows the new label. Two
warm-ups, then the median of 20 edits: `hot_reload_ms`, with `hot_reload_runs_ms` and
`hot_reload_method`.

- **Uni** (macOS): `UNI_DEV_PHASES=1 uni dev main.uni` with `BENCH_MODE=hot`; `uni dev` swaps the
  changed functions into the running program, and the window's loop takes them at its next
  turn. `hot_reload_phases_ms`: `watch` (write to seen), `settle` (uni dev's 40 ms debounce),
  `load` and `check` (parse and type-check), `compile`, `swap`, `present` (swapped to the frame
  shown, layout and drawing included). Uni on iOS: n/a (uni dev runs programs on the Mac).
- **Flutter**: `flutter run` (debug, JIT) with `r` sent right after each write; macOS and the
  Simulator.
- **React Native**: Fast Refresh, Metro and a Debug build on the Simulator
  (`hot.build` in entries.json builds it).
- **One**: `one dev --target ios-simulator`; **NitroUI**: `bun run start`, then `i`. Both get the
  mode from a file the harness rewrites (`BENCH_MODE_OVERRIDE`), since their dev tools start the
  app themselves.
- **SwiftUI, UIKit, AppKit**: n/a (no hot reload in a running app without Xcode Previews or
  InjectionIII).

## What is least certain

Written without a Mac: nothing here has been compiled or run on Apple's systems. Expect to fix:

- **The probe** ([bench_probe.m](probe/bench_probe.m)): it compiles under ARC (Xcode, CocoaPods)
  and without it (SwiftPM, Uni); `kp_proc.p_starttime`; the swizzle of `nextDrawable` for Uni.
  If a `first_frame_ms` looks too small, the run-loop observer fired before the commit.
- **React Native**: `patch_ios.py` assumes a Swift AppDelegate whose root view is started with
  `in: window,` (it adds `initialProperties` with the mode there; else the app runs `list`), and
  declares the probe's C functions with `@_silgen_name`. A JS `shown` may reach the main thread
  before Fabric mounts the change: then `list_open_ms`/`grid_*` are a frame short.
- **Flutter**: the plugin compiles the probe by `#include` through a header search path computed
  from the podspec's real path; if CocoaPods cannot find it, copy `bench_probe.{h,m}` into
  `flutter/bench_probe/darwin/Classes/`. The FrameTiming clock is assumed to be
  `Timeline.now`'s; if not, the stats say `frametiming-unclipped`.
- **One and NitroUI**: written from their docs (One 3.9.1, NitroUI's repository of 2026-12-14),
  never built. One: the PeachModule package (Swift 5 mode), `UI.VirtualList`'s props, CSS
  support for `position: absolute`. NitroUI: `bun run nitro-ui module Bench` creating
  `Modules/Bench` (with `src/`, `ios/`, `android/`), the generated `HybridBenchSpec` signatures,
  and the `anchorItem` the chat starts with. NitroUI needs Xcode 27 per its README.
- **devicectl**: `--environment-variables` takes JSON; the probe also reads `--bench-mode`
  from the arguments, which `devicectl` passes after the bundle id.
- The Simulator's `log stream` through `simctl spawn` for the dev-mode apps' BENCH lines.

## Caveats

- **The Simulator is not a phone**: a Mac process on the Mac's CPU and GPU. Its results are
  marked `target: simulator` and their notes start with SIMULATOR; use a device.
- **Flutter has no release mode on the Simulator**: the iOS entry is off unless named, and its
  Simulator build is debug; measure Flutter on a device.
- **Balls**: Uni, SwiftUI, AppKit, UIKit and Flutter draw every ball in one view; React Native,
  One and NitroUI use a view per ball, their usual way (`balls_method`).
- **What you ship**: SwiftUI, UIKit and AppKit come with the system; One and NitroUI bundle
  their engines; `size_mb` counts the .app only.

## Into the video

[../video/apple_data.py](../video/apple_data.py) writes the reel's data file for one platform
from `out/apple-results.json` (a device's iOS results when there are any, else the Simulator's),
and [../video/reel.uni](../video/reel.uni) renders each platform's reel; ffmpeg joins them:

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
