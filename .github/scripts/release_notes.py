#!/usr/bin/env python3
"""The notes of a release on GitHub, taken from CHANGELOG.md.

    python3 .github/scripts/release_notes.py v0.2.0-rc.1 > notes.md
    python3 .github/scripts/release_notes.py --self-test

A release takes the section of its version: `## 0.2.0 (2027-01-08)`, or `## 0.2.0` before the
day is known. A candidate or a nightly takes that of the release it leads to, unless it has one
of its own. No such section is an error, so that a release without notes stops before it is
published.
"""

import os
import re
import sys

REPO = os.environ.get("GITHUB_REPOSITORY", "michaelessiet/uni-lang")


def section(changelog, version):
    """The text under the heading of `version`, or `None`."""
    out = None
    for line in changelog.splitlines():
        if line.startswith("## "):
            if out is not None:
                break
            if line[3:].split(" ")[0] == version:
                out = []
        elif out is not None:
            out.append(line)
    text = "\n".join(out or []).strip()
    return text or None


def unwrap(text):
    """Joins the lines of a paragraph or a list item: GitHub shows each line break of a
    release's notes, where a file's are only spaces."""
    out = []
    fenced = False
    for line in text.splitlines():
        fence = line.lstrip().startswith("```")
        # What starts something of its own, or comes after an empty line, stays on its own line.
        starts = re.match(r"\s*([-*+] |\d+\. |#|\||>)", line)
        if fenced or fence or starts or not line.strip() or not out or not out[-1].strip() or out[-1].lstrip().startswith(("#", "```")):
            out.append(line)
        else:
            out[-1] += " " + line.strip()
        if fence:
            fenced = not fenced
    return "\n".join(out)


def absolute_links(text, tag):
    """Links to files of the repository, as they are at the release's tag."""
    return re.sub(r"\]\((?!https?://|#)([^)]+)\)", rf"](https://github.com/{REPO}/blob/{tag}/\1)", text)


def notes(changelog, tag):
    version = tag.removeprefix("v")
    base = re.split(r"[-+]", version)[0]
    text = section(changelog, version) or section(changelog, base)
    if text is None:
        sys.exit(f"CHANGELOG.md has no section for {version}: name it `## {base}`, with what changed under it")
    candidate = version != base
    raw = f"https://raw.githubusercontent.com/{REPO}/main/install.sh"
    if candidate:
        head = (
            f"A version to try before Uni {base}. The installer gives it only when asked for it by name:\n\n"
            f"```\ncurl -fsSL {raw} | UNI_VERSION={version} sh\n```\n\n"
            "Run the installer without `UNI_VERSION` to go back to the latest release."
        )
    else:
        head = f"Install on Linux or macOS:\n\n```\ncurl -fsSL {raw} | sh\n```"
    return (
        f"Uni is experimental: until 1.0, a release may break programs.\n\n{head}\n\n"
        "Or download the archive for your platform below, check it against its `.sha256` file, and put "
        "`uni` on your `PATH`. Uni needs a C compiler (clang, cc or gcc) to build programs.\n\n"
        f"## What changed\n\n{unwrap(absolute_links(text, tag))}\n"
    )


def self_test():
    log = "\n".join([
        "# Changelog", "", "## Unreleased", "", "- Later.", "", "## 0.2.0", "", "### Added", "",
        "- One thing", "  on two lines ([0001](docs/x.md)).", "- [Another](https://a.b/c).", "",
        "```", "a", "b", "```", "", "## 0.1.0 (2026-12-08)", "", "First."])
    final = notes(log, "v0.2.0")
    assert "- One thing on two lines ([0001](https://github.com/" + REPO + "/blob/v0.2.0/docs/x.md)).\n- [Another](https://a.b/c)." in final, final
    assert "### Added\n\n- One" in final and "a\nb\n```" in final, final
    assert "Later" not in final and "First" not in final and "UNI_VERSION" not in final, final
    candidate = notes(log, "v0.2.0-rc.1")
    assert "UNI_VERSION=0.2.0-rc.1" in candidate and "blob/v0.2.0-rc.1/" in candidate, candidate
    assert "First." in notes(log, "v0.1.0")
    for missing in ["v0.3.0", "v0.2"]:
        try:
            notes(log, missing)
        except SystemExit:
            continue
        raise AssertionError(f"{missing} has no section")


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    if sys.argv[1] == "--self-test":
        self_test()
        return
    root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
    with open(os.path.join(root, "CHANGELOG.md"), encoding="utf-8") as f:
        sys.stdout.write(notes(f.read(), sys.argv[1]))


main()
