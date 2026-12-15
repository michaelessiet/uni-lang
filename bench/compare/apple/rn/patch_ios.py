#!/usr/bin/env python3
"""Prepare a fresh React Native app (`npx @react-native-community/cli init ListRN`) for the
benchmark's iOS runs. Run from bench/compare/apple:

    python3 -I rn/patch_ios.py rn/ListRN

It changes two files of ios/<Name>/:
  - AppDelegate.swift: when the JS side logs FIRST_FRAME (App.tsx does, after its first
    render), the line is written to standard output, where `xcrun simctl launch --console-pty`
    shows it. A release build otherwise logs only errors, and not to standard output.
  - Info.plist: the launch screen is a plain one (UILaunchScreen) instead of the template's
    storyboard with the app's name on it, like the other apps, so that watching the screen
    does not take its text for the list.
It is safe to run again.
"""
import os
import plistlib
import re
import sys

MARK = "bench/compare: FIRST_FRAME"
HOOK = f"""
    // {MARK}. App.tsx logs it after its first render; write it to standard output.
    RCTSetLogThreshold(.info)
    RCTSetLogFunction {{ _, _, _, _, message in
      if (message as String?)?.contains("FIRST_FRAME") == true {{
        FileHandle.standardOutput.write(Data("FIRST_FRAME\\n".utf8))
      }}
    }}
"""


def explicit_return(src):
    """Newer templates (0.89) end didFinishLaunching with a bare `true`, a single expression's
    implicit return, which the hook's lines before it would break: it becomes `return true`."""
    at = src.find("didFinishLaunchingWithOptions")
    if at < 0:
        return src
    return src[:at] + re.sub(r"\n(\s+)true\n(\s*)\}", r"\n\1return true\n\2}", src[at:], count=1)


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    root = os.path.join(sys.argv[1], "ios")
    # Not xcodebuild's own folder (-derivedDataPath ios/build), when patching again after a build.
    apps = [d for d in os.listdir(root) if d not in ("build", "Pods") and os.path.exists(os.path.join(root, d, "Info.plist"))]
    if len(apps) != 1:
        sys.exit(f"expected one app folder with an Info.plist in {root}, found {apps}")
    app = os.path.join(root, apps[0])

    delegate = os.path.join(app, "AppDelegate.swift")
    if not os.path.exists(delegate):
        sys.exit(f"{delegate} not found: this template's AppDelegate is not Swift; add the lines of HOOK "
                 "to its didFinishLaunching by hand")
    with open(delegate) as f:
        src = f.read()
    fixed = explicit_return(src)
    if fixed != src:
        src = fixed
        with open(delegate, "w") as f:
            f.write(src)
    if MARK not in src:
        at = src.find("didFinishLaunchingWithOptions")
        brace = src.find("{", src.find("-> Bool", at)) if at >= 0 else -1
        if brace < 0:
            sys.exit(f"cannot find application(_:didFinishLaunchingWithOptions:) in {delegate}")
        end = src.index("\n", brace)
        src = src[:end + 1] + HOOK.lstrip("\n") + src[end + 1:]
        if "import React\n" not in src:
            src = "import React\n" + src
        src = explicit_return(src)
        with open(delegate, "w") as f:
            f.write(src)
        print(f"patched {delegate}")

    info = os.path.join(app, "Info.plist")
    with open(info, "rb") as f:
        plist = plistlib.load(f)
    if "UILaunchStoryboardName" in plist or "UILaunchScreen" not in plist:
        plist.pop("UILaunchStoryboardName", None)
        plist["UILaunchScreen"] = {}
        with open(info, "wb") as f:
            plistlib.dump(plist, f)
        print(f"patched {info}")


if __name__ == "__main__":
    main()
