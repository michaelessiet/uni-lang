#!/usr/bin/env python3
"""Prepare a fresh React Native app (`npx @react-native-community/cli init BenchRN`) for the
benchmark's iOS runs. Run from bench/compare/apple, then `pod install` again:

    python3 -I rn/patch_ios.py rn/BenchRN
    (cd rn/BenchRN/ios && pod install)

It changes, in the app:
  - App.tsx: replaced by rn/App.tsx (every mode).
  - ios/Podfile: the probe (../probe, BenchProbe.podspec) as a local pod of the app's target.
  - ios/<Name>/AppDelegate.swift:
      * every console line of the JS side that starts with "BENCHCMD " goes to the probe's
        bench_command (probe/bench_probe.h): App.tsx runs each mode's script that way. A
        release build otherwise logs only errors, and not to standard output;
      * the root component gets the mode (BENCH_MODE, or --bench-mode) as its `mode` property.
  - ios/<Name>/Info.plist: the launch screen is a plain one (UILaunchScreen) instead of the
    template's storyboard with the app's name on it, like the other apps; and
    CADisableMinimumFrameDurationOnPhone, so that ProMotion iPhones may draw at 120 Hz, as the
    other apps may.
It is safe to run again.
"""
import os
import plistlib
import re
import shutil
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
PROBE = os.path.normpath(os.path.join(HERE, "..", "probe"))

MARK = "bench/compare: BENCHCMD"
# The probe's C functions, declared by their symbol names: no bridging header to add to the
# Xcode project, and no module to import from the pod.
DECLS = f"""
// {MARK}: the probe's functions (bench/compare/apple/probe/bench_probe.h).
@_silgen_name("bench_command") func bench_command(_ line: UnsafePointer<CChar>)
@_silgen_name("bench_mode") func bench_mode() -> UnsafePointer<CChar>
"""
HOOK = f"""
    // {MARK}. App.tsx runs each mode's script by logging "BENCHCMD <command>".
    RCTSetLogThreshold(.info)
    RCTSetLogFunction {{ _, _, _, _, message in
      guard let message = message as String?, let at = message.range(of: "BENCHCMD ") else {{ return }}
      for line in message[at.upperBound...].split(separator: "\\n") {{
        bench_command(String(line))
      }}
    }}
"""


def explicit_return(src):
    """Newer templates (0.79+) end didFinishLaunching with a bare `true`, a single expression's
    implicit return, which the hook's lines before it would break: it becomes `return true`."""
    at = src.find("didFinishLaunchingWithOptions")
    if at < 0:
        return src
    return src[:at] + re.sub(r"\n(\s+)true\n(\s*)\}", r"\n\1return true\n\2}", src[at:], count=1)


def patch_delegate(delegate):
    with open(delegate) as f:
        src = f.read()
    before = src
    src = explicit_return(src)
    if MARK not in src:
        at = src.find("didFinishLaunchingWithOptions")
        brace = src.find("{", src.find("-> Bool", at)) if at >= 0 else -1
        if brace < 0:
            sys.exit(f"cannot find application(_:didFinishLaunchingWithOptions:) in {delegate}")
        end = src.index("\n", brace)
        src = src[:end + 1] + HOOK.lstrip("\n") + src[end + 1:]
        if "import React\n" not in src:
            src = "import React\n" + src
        # The declarations after the imports.
        last = max(m.end() for m in re.finditer(r"^import .*$", src, re.M))
        src = src[:last] + "\n" + DECLS + src[last:]
        # The mode, as the root component's initial properties.
        src, n = re.subn(r"(\n(\s*)in: window,\n)",
                         r'\1\2initialProperties: ["mode": String(cString: bench_mode())],\n',
                         src, count=1)
        if n == 0:
            print(f"warning: no `in: window,` in {delegate}: pass "
                  'initialProperties: ["mode": String(cString: bench_mode())] to the root view '
                  "by hand, or App.tsx runs the list mode", file=sys.stderr)
        src = explicit_return(src)
    if src != before:
        with open(delegate, "w") as f:
            f.write(src)
        print(f"patched {delegate}")


def patch_podfile(podfile, app_name):
    with open(podfile) as f:
        src = f.read()
    if "BenchProbe" in src:
        return
    rel = os.path.relpath(PROBE, os.path.dirname(podfile))
    m = re.search(r"^target '[^']+' do\n", src, re.M)
    if not m:
        sys.exit(f"no `target '...' do` in {podfile}")
    src = src[:m.end()] + f"  pod 'BenchProbe', :path => '{rel}'\n" + src[m.end():]
    with open(podfile, "w") as f:
        f.write(src)
    print(f"patched {podfile}")


def patch_plist(info):
    with open(info, "rb") as f:
        plist = plistlib.load(f)
    changed = False
    if "UILaunchStoryboardName" in plist or "UILaunchScreen" not in plist:
        plist.pop("UILaunchStoryboardName", None)
        plist["UILaunchScreen"] = {}
        changed = True
    if plist.get("CADisableMinimumFrameDurationOnPhone") is not True:
        plist["CADisableMinimumFrameDurationOnPhone"] = True
        changed = True
    if changed:
        with open(info, "wb") as f:
            plistlib.dump(plist, f)
        print(f"patched {info}")


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    project = sys.argv[1]
    root = os.path.join(project, "ios")
    # Not xcodebuild's own folder (-derivedDataPath ios/build), when patching again after a build.
    apps = [d for d in os.listdir(root)
            if d not in ("build", "Pods") and os.path.exists(os.path.join(root, d, "Info.plist"))]
    if len(apps) != 1:
        sys.exit(f"expected one app folder with an Info.plist in {root}, found {apps}")
    app = os.path.join(root, apps[0])

    shutil.copyfile(os.path.join(HERE, "App.tsx"), os.path.join(project, "App.tsx"))
    patch_podfile(os.path.join(root, "Podfile"), apps[0])
    delegate = os.path.join(app, "AppDelegate.swift")
    if not os.path.exists(delegate):
        sys.exit(f"{delegate} not found: this template's AppDelegate is not Swift; add the lines of "
                 "DECLS and HOOK by hand")
    patch_delegate(delegate)
    patch_plist(os.path.join(app, "Info.plist"))


if __name__ == "__main__":
    main()
