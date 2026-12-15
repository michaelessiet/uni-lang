#!/usr/bin/env python3
"""Write the reel's data file for one Apple platform from ../out/apple-results.json, which
../apple/run_apple.py writes. Run it from anywhere; the screenshot paths it writes are relative
to this folder, where the reel runs:

    python3 -I bench/compare/video/apple_data.py macos > bench/compare/video/data-macos.txt
    python3 -I bench/compare/video/apple_data.py ios > bench/compare/video/data-ios.txt

A line a framework (Uni first): name|version|launch_ms|memory_mb|size_mb|screenshot, with the
median launch time, the median physical footprint and the size of the .app; then the platform's
heading, the bars' titles and the notes (reel.uni says what each line is).
"""
import json
import os
import statistics
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
COMPARE = os.path.dirname(HERE)
NAMES = {"uni": "Uni", "swiftui": "SwiftUI", "appkit": "AppKit", "uikit": "UIKit", "electron": "Electron",
         "tauri": "Tauri", "flutter": "Flutter", "rn": "React Native", "one": "One", "nitroui": "NitroUI"}
HEADINGS = {"macos": "macOS", "ios": "iOS"}


def main():
    if len(sys.argv) < 2 or sys.argv[1] not in HEADINGS:
        sys.exit(__doc__)
    platform = sys.argv[1]
    path = sys.argv[2] if len(sys.argv) > 2 else os.path.join(COMPARE, "out", "apple-results.json")
    with open(path) as f:
        doc = json.load(f)
    # Launch results only (a hot-reload result has none); on iOS, a device's when there are any.
    results = [r for r in doc["results"] if r["platform"] == platform and r.get("launch_median_ms") is not None]
    targets = {r.get("target") or ("macos" if platform == "macos" else "simulator") for r in results}
    target = "device" if "device" in targets else ("simulator" if platform == "ios" else "macos")
    results = [r for r in results if (r.get("target") or target) == target]
    if not results:
        sys.exit(f"no {platform} results in {path}")
    results.sort(key=lambda r: r["name"] != "uni")
    machines = doc.get("machines", {})
    mach = machines.get(f"{platform}/{target}") or machines.get(platform, {})

    lines = [f"platform|{HEADINGS[platform]}"]
    for r in results:
        shot = r.get("screenshot") or ""
        if shot:
            shot = os.path.relpath(os.path.join(COMPARE, shot), HERE)
        version = r["version"].split(" (")[0]
        lines.append("|".join([NAMES.get(r["name"], r["name"]), version, f"{r['launch_median_ms']:.0f}",
                               f"{r['footprint_mb']:.1f}", f"{r['size_mb']:.2f}", shot]))

    runs = statistics.median(len(r["launch_ms"]) for r in results)
    methods = {r["method"] for r in results}
    if methods == {"probe"}:
        lines.append(f"launch|Launch to first frame|median of {runs:.0f} warm launches, from the process's start to its "
                     "first frame shown · lower is better")
    elif methods == {"screen"}:
        how = "timed by watching the window" if platform == "macos" else "timed by watching the Simulator's screen"
        lines.append(f"launch|Launch to pixels on screen|median of {runs:.0f} warm launches, {how} · lower is better")
    elif methods == {"log"}:
        lines.append(f"launch|Launch to first frame|median of {runs:.0f} warm launches, to the app's own first-frame "
                     "report · lower is better")
    else:
        by_screen = " and ".join(NAMES.get(r["name"], r["name"]) for r in results if r["method"] == "screen")
        lines.append(f"launch|Launch to first frame|median of {runs:.0f} warm launches; {by_screen} timed by "
                     "the screen, the others by their own report · lower is better")
    lines.append("memory|Memory|physical footprint of all its processes, 1 s after the first frame · lower is better")
    lines.append("size|What you ship|the .app on disk; the system's frameworks are not counted · lower is better")

    chip = mach.get("cpu", "a Mac")
    if platform == "macos":
        lines.append(f"note|The same 10,000-row list in each, a 400×700 window, on macOS {mach.get('macos', '')} ({chip})")
        lines.append("note|Launch: from exec to the list's rows in the window's pixels, read from the window server")
        lines.append("note|Memory: physical footprint, as Activity Monitor shows it; Tauri's includes its WebKit processes")
        lines.append("note|Size: the .app bundle; AppKit, SwiftUI, WebKit and Metal come with macOS")
        lines.append("note|Uni's window is AppKit's, drawn by Uni's own renderer with Metal")
    else:
        if target == "device":
            lines.append(f"note|The same 10,000-row list in each, on {mach.get('device', 'an iPhone')}")
        else:
            lines.append(f"note|The same 10,000-row list in each, on the iOS Simulator "
                         f"({mach.get('device') or mach.get('simulator', '?')}) on {chip}")
            lines.append("note|A simulator is not a phone: times and memory on a device differ")
        if "log" in methods:
            lines.append("note|Launch: from `simctl launch` to the app's own report of its first frame with the list")
        if "screen" in methods:
            lines.append("note|Launch: from `simctl launch` to the list's rows in the Simulator's window")
        lines.append("note|Memory: physical footprint of the app's process; size: the simulator build's .app")
    print("\n".join(lines))


if __name__ == "__main__":
    main()
