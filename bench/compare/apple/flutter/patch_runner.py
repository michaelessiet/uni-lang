#!/usr/bin/env python3
"""Prepare Flutter's runners here for the benchmark, after
`flutter create --platforms=ios,macos --org dev.uni --project-name bench .`. Run from this
folder (bench/compare/apple/flutter):

    python3 -I patch_runner.py

  - macos/Runner/MainFlutterWindow.swift: a 400x700 window titled "Bench", as the other apps'.
  - ios/Runner/Info.plist: CADisableMinimumFrameDurationOnPhone, so that ProMotion iPhones may
    draw at 120 Hz (the template has it in recent versions).
  - macos/Podfile, ios/Podfile: platform versions the probe's pod accepts.
The probe itself comes in as the plugin bench_probe/ (pubspec.yaml), which needs no patch.
It is safe to run again.
"""
import os
import plistlib
import re
import shutil
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def main():
    window = os.path.join(HERE, "macos", "Runner", "MainFlutterWindow.swift")
    if os.path.isdir(os.path.dirname(window)):
        shutil.copyfile(os.path.join(HERE, "MainFlutterWindow.swift"), window)
        print(f"wrote {window}")
    info = os.path.join(HERE, "ios", "Runner", "Info.plist")
    if os.path.exists(info):
        with open(info, "rb") as f:
            plist = plistlib.load(f)
        plist["CADisableMinimumFrameDurationOnPhone"] = True
        with open(info, "wb") as f:
            plistlib.dump(plist, f)
        print(f"patched {info}")
    for podfile, line in ((os.path.join(HERE, "ios", "Podfile"), "platform :ios, '13.0'"),
                          (os.path.join(HERE, "macos", "Podfile"), "platform :osx, '10.15'")):
        if not os.path.exists(podfile):
            continue
        with open(podfile) as f:
            src = f.read()
        fixed = re.sub(r"^#\s*platform :(ios|osx), .*$", line, src, count=1, flags=re.M)
        if fixed != src:
            with open(podfile, "w") as f:
                f.write(fixed)
            print(f"patched {podfile}")
    if not os.path.isdir(os.path.join(HERE, "macos")) and not os.path.isdir(os.path.join(HERE, "ios")):
        sys.exit("no ios/ or macos/ here: run flutter create first (see the docstring)")


if __name__ == "__main__":
    main()
