# Benchmark run on a Mac: Uni against SwiftUI, UIKit, AppKit, React Native, Flutter, One and NitroUI

You're working in `michaelessiet/uni-lang` on a Mac with Xcode, and an iPhone or iPad on USB if
one is available. Your job is to build the benchmark apps on branch `claude/bench-apple-v2`, run
them, fix what fails to build or run, and push the results and screen recordings back to that
branch. Another session will use them for a comparison video modelled on One's benchmark reel.

## Before you start

- Keep the screen unlocked for the whole run: `caffeinate -d &`. Close other apps.
- Allow Screen Recording for your terminal, in System Settings, Privacy & Security, Screen
  Recording. The clips need it.
- Plug the device in, unlock it, trust the Mac, and turn on Developer Mode. Keep the device on
  power with its screen locked open (Settings, Display, Auto-Lock: Never).
- `export TEAM=<your Apple team id>` for signing device builds.
- Tools: xcodegen, cocoapods, node, ffmpeg, flutter, bun, and the `one` CLI. Install any that
  are missing with Homebrew or their own installers.

## Rules

- Push only to `claude/bench-apple-v2`. Never merge, rebase, amend or force-push. Never skip or
  disable a test.
- End each commit with:
  ```
  Co-Authored-By: Claude <noreply@anthropic.com>
  ```
- Don't change what a mode measures to make a number look better. If an app can't do a mode,
  record it as n/a with the reason.

## Steps

From the repo root, with `B=bench/compare`:

1. `git fetch origin && git checkout claude/bench-apple-v2 && (cd compiler && cargo build --release)`
2. Build every app with the commands in `$B/apple/README.md`, section "Building". This includes
   the one-time steps:
   - `flutter create` plus `patch_runner.py`
   - React Native init plus `patch_ios.py` plus `pod install`
   - `one/setup.sh` and `nitroui/setup.sh`
3. Fix what doesn't build. These are the parts written without a Mac, most likely to need work:
   - the probe's run-loop observer timing
   - React Native's `@_silgen_name` declarations and the `initialProperties` patch
   - the Flutter plugin's `#include` through a header search path
   - `devicectl --environment-variables`
   - `simctl spawn log stream` for the dev-mode lines
   - One's PeachModule package, the generated Nitro signatures, and `anchorItem`
   - the Swift probe's `p_un.__p_starttime` and `task_self_trap()`

   NitroUI needs Xcode 27, per its README. If it won't build on this Mac, record it as n/a with
   the reason and carry on.

   Commit each fix with a message that says what was wrong.
4. macOS: `python3 -I $B/apple/run_apple.py macos --clips`
5. iOS on the device: `python3 -I $B/apple/run_apple.py ios --target device --build --clips`
6. iOS on the Simulator. This is a fallback, labelled as Simulator in the results; run it even
   with a device:
   `python3 -I $B/apple/run_apple.py ios --target simulator --device "iPhone 17 Pro"`
7. The ball test in the iOS Simulator, which Michael asked for. One's reel shows 16,000 balls at
   60 fps; record the most balls each app holds at 60 fps, with a clip of each:
   `python3 -I $B/apple/run_apple.py ios --target simulator --device "iPhone 17 Pro" --modes balls --clips`
   Do the same on macOS (`macos --modes balls --clips`) and, if a device is plugged in, on it
   (`ios --target device --modes balls --clips`). Uni's renderer for balls was sped up in PR #84
   (branch `claude/ui-render-perf`). Merge that branch into yours locally if it isn't on main
   yet (`git merge origin/claude/ui-render-perf`), and say which you measured.
8. Hot reload:
   - `python3 -I $B/apple/run_apple.py macos --only hot_reload`
   - `python3 -I $B/apple/run_apple.py ios --only hot_reload`
   - Report Uni's per-phase breakdown (watch, settle, check, compile, swap, present).
9. iOS cold launches: reboot the device, wait 2 minutes, then run, once per app:
   `python3 -I $B/apple/run_apple.py ios --target device --cold --runs 1 --only <app> --modes list`
10. Uni's step-by-step trace, if branch `claude/ios-perf` exists:
   - Build Uni's list app from it.
   - Run it once with `UNI_UI_TRACE=1` on macOS and once on the device.
   - Save the `ui-trace` lines to `$B/out/trace-macos.txt` and `$B/out/trace-ios.txt`.
   - Give the time for each of these steps: the shader library (loaded, or compiled from
     source), each pipeline, `nextDrawable`, the first present, and the frame rate while
     scrolling (60 or 120 Hz).

## What to push

- `$B/out/apple-results.json`, with every app and every mode filled in, or n/a with its reason.
- The clips, in `$B/out/clips/`. Re-encode each with
  `ffmpeg -i in.mov -c:v libx264 -crf 26 -preset slow -an -vf scale=-2:1080 out.mp4`, so that
  each one stays under about 8 MB.
- The trace files from step 10, if you ran it.
- In your final message, list:
  - the machine and device models, and the OS versions;
  - each app and mode that's n/a, and why;
  - the fixes you made;
  - anything that looked wrong in the numbers. For example, a footprint spike like the earlier
    209 MB for Uni on macOS: say whether it's still there and what the trace shows.
