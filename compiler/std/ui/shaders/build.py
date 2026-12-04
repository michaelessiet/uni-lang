#!/usr/bin/env python3
"""Compiles the renderer's shaders (docs/std/ui.md, "The GPU renderer").

The GLSL sources here are compiled with glslang to SPIR-V, which is written as C arrays into
compiler/std/native/gpu_shaders.h for the Vulkan backend (compiler/std/native/gpu.c), and
translated with SPIRV-Cross to Metal Shading Language in msl/, checked in for the Metal
backend, which does not run them yet. Programs need neither tool: the outputs are checked in.

    python3 compiler/std/ui/shaders/build.py           # write the outputs
    python3 compiler/std/ui/shaders/build.py --check   # fail if they differ from the sources

It needs glslangValidator and spirv-cross (Debian and Ubuntu: glslang-tools, spirv-cross).
The outputs depend on the tools' versions, which the header records: `--check` with other
versions says so and passes, so only a machine with the recorded versions can catch drift.
"""

import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
HEADER = os.path.normpath(os.path.join(HERE, "..", "..", "native", "gpu_shaders.h"))
MSL = os.path.join(HERE, "msl")

# Each pipeline's stages, in the order gpu.c's table names them.
STAGES = [
    "quad.vert", "quad.frag",
    "shadow.vert", "shadow.frag",
    "underline.vert", "underline.frag",
    "mono.vert", "mono.frag",
    "poly.vert", "poly.frag",
    "path.vert", "path.frag",
    "rect.vert",
    "copy.frag", "blur.frag", "layer.frag", "backdrop.frag",
]


def run(cmd):
    out = subprocess.run(cmd, capture_output=True, text=True)
    if out.returncode != 0:
        sys.exit("{} failed:\n{}{}".format(" ".join(cmd), out.stdout, out.stderr))
    return out.stdout


def versions():
    glslang = run(["glslangValidator", "--version"])
    m = re.search(r"Glslang Version: (\S+)", glslang)
    cross = subprocess.run(["spirv-cross", "--revision"], capture_output=True, text=True)
    lines = (cross.stdout + cross.stderr).strip().splitlines()
    revision = lines[0] if lines else "unknown"
    if "Debian package" in revision and shutil.which("dpkg-query"):
        # Debian's build has no revision of its own: the package's version says which it is.
        pkg = subprocess.run(["dpkg-query", "-W", "-f=${Version}", "spirv-cross"], capture_output=True, text=True)
        if pkg.returncode == 0 and pkg.stdout.strip():
            revision = pkg.stdout.strip()
    return "glslang {}, SPIRV-Cross {}".format(m.group(1) if m else "unknown", revision)


def c_name(stage):
    return "uni_gpu_spv_" + stage.replace(".", "_")


def build(tmp):
    """The header's text and the MSL files' texts, by name."""
    tools = versions()
    lines = [
        "/* The SPIR-V of the renderer's shaders, written by compiler/std/ui/shaders/build.py from",
        " * the GLSL sources beside it with {}. Do not edit. */".format(tools),
        "#include <stdint.h>",
        "",
    ]
    msl = {}
    for stage in STAGES:
        spv = os.path.join(tmp, stage + ".spv")
        run(["glslangValidator", "-V", "--target-env", "vulkan1.0", "-o", spv, os.path.join(HERE, stage)])
        data = open(spv, "rb").read()
        words = [int.from_bytes(data[i:i + 4], "little") for i in range(0, len(data), 4)]
        lines.append("static const uint32_t {}[{}] = {{".format(c_name(stage), len(words)))
        for i in range(0, len(words), 8):
            lines.append("    " + ", ".join("0x{:08x}".format(w) for w in words[i:i + 8]) + ",")
        lines.append("};")
        lines.append("")
        name, kind = stage.split(".")
        entry = "{}_{}".format(name, kind)
        model = "vert" if kind == "vert" else "frag"
        out = os.path.join(tmp, stage + ".metal")
        run(["spirv-cross", spv, "--msl", "--msl-version", "20100", "--rename-entry-point", "main", entry, model, "--output", out])
        msl[stage + ".metal"] = "// Written by compiler/std/ui/shaders/build.py from {} with {}. Do not edit.\n".format(stage, tools) + open(out).read()
    return "\n".join(lines), msl, tools


def main():
    check = "--check" in sys.argv[1:]
    for tool in ["glslangValidator", "spirv-cross"]:
        if shutil.which(tool) is None:
            sys.exit("{} is not installed (Debian and Ubuntu: apt install glslang-tools spirv-cross)".format(tool))
    with tempfile.TemporaryDirectory() as tmp:
        header, msl, tools = build(tmp)
    if not check:
        open(HEADER, "w").write(header)
        os.makedirs(MSL, exist_ok=True)
        for name in os.listdir(MSL):
            if name not in msl:
                os.remove(os.path.join(MSL, name))
        for name, text in msl.items():
            open(os.path.join(MSL, name), "w").write(text)
        print("wrote {} and {} MSL files ({})".format(os.path.relpath(HEADER), len(msl), tools))
        return
    have = open(HEADER).read() if os.path.exists(HEADER) else ""
    m = re.search(r"with (glslang .*?)\. Do not edit", have)
    if m and m.group(1) != tools:
        print("skipped: the shaders were compiled with {}, and this machine has {}".format(m.group(1), tools))
        return
    stale = []
    if have != header:
        stale.append(os.path.relpath(HEADER))
    for name, text in msl.items():
        path = os.path.join(MSL, name)
        if not os.path.exists(path) or open(path).read() != text:
            stale.append(os.path.relpath(path))
    extra = [n for n in (os.listdir(MSL) if os.path.isdir(MSL) else []) if n not in msl]
    stale.extend(os.path.join(os.path.relpath(MSL), n) for n in extra)
    if stale:
        sys.exit("the compiled shaders differ from their sources; run python3 compiler/std/ui/shaders/build.py:\n  " + "\n  ".join(stale))
    print("the compiled shaders match their sources ({})".format(tools))


if __name__ == "__main__":
    main()
