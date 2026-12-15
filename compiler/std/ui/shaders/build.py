#!/usr/bin/env python3
"""Compiles the renderer's shaders (docs/std/ui.md, "The GPU renderer").

The GLSL sources here are compiled with glslang to SPIR-V, which is written as C arrays into
compiler/std/native/gpu_shaders.h for the Vulkan backend (compiler/std/native/gpu.c), and
translated with SPIRV-Cross to Metal Shading Language in msl/, checked in, and written as C
strings into compiler/std/native/gpu_msl.h for the Metal backend (compiler/std/ui/metal.uni),
which loads them compiled into a Metal library by `uni build`, or compiles them when a device
opens. Programs need neither tool: the outputs are checked in. Metal's clip space has y up, not
down as Vulkan's: each vertex stage's MSL flips it as it returns (FLIP).

    python3 compiler/std/ui/shaders/build.py           # write the outputs
    python3 compiler/std/ui/shaders/build.py --check   # fail if they differ from the sources
    python3 compiler/std/ui/shaders/build.py --msl     # write gpu_msl.h from msl/ alone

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
MSL_HEADER = os.path.normpath(os.path.join(HERE, "..", "..", "native", "gpu_msl.h"))
MSL = os.path.join(HERE, "msl")

# Each pipeline's stages, in the order gpu.c's table names them.
STAGES = [
    "quad.vert", "quad.frag",
    "shadow.vert", "shadow.frag",
    "underline.vert", "underline.frag",
    "mono.vert", "mono.frag",
    "poly.vert", "poly.frag",
    "path.vert", "path.frag",
    "gradient.vert", "gradient.frag",
    "rect.vert",
    "copy.frag", "blur.frag", "layer.frag", "backdrop.frag",
]


# What each vertex stage's MSL does before it returns: Metal's clip space has y up.
FLIP = ("    return out;", "    out.gl_Position.y = -out.gl_Position.y;\n    return out;")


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
        text = open(out).read()
        if kind == "vert":
            text = text.replace(*FLIP)
        msl[stage + ".metal"] = "// Written by compiler/std/ui/shaders/build.py from {} with {}. Do not edit.\n".format(stage, tools) + text
    return "\n".join(lines), msl, tools


def msl_header(msl):
    """gpu_msl.h's text: each stage's MSL as a C string, in STAGES' order, which needs no tool."""
    lines = [
        "/* The Metal Shading Language of the renderer's shaders, as C strings in the order of",
        " * build.py's STAGES, written by compiler/std/ui/shaders/build.py from msl/. Do not edit. */",
        "",
        "static const char *const uni_gpu_msl_sources[] = {",
    ]
    for stage in STAGES:
        text = msl[stage + ".metal"]
        lines.append("    /* {} */".format(stage))
        for line in text.splitlines(keepends=True):
            lines.append("    \"" + line.replace("\\", "\\\\").replace("\"", "\\\"").replace("\n", "\\n") + "\"")
        lines.append("    ,")
    lines.append("};")
    return "\n".join(lines) + "\n"


def checked_in_msl():
    return {stage + ".metal": open(os.path.join(MSL, stage + ".metal")).read() for stage in STAGES}


def main():
    check = "--check" in sys.argv[1:]
    if "--msl" in sys.argv[1:]:
        open(MSL_HEADER, "w").write(msl_header(checked_in_msl()))
        print("wrote {}".format(os.path.relpath(MSL_HEADER)))
        return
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
        open(MSL_HEADER, "w").write(msl_header(msl))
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
    have_msl = open(MSL_HEADER).read() if os.path.exists(MSL_HEADER) else ""
    if have_msl != msl_header(msl):
        stale.append(os.path.relpath(MSL_HEADER))
    extra = [n for n in (os.listdir(MSL) if os.path.isdir(MSL) else []) if n not in msl]
    stale.extend(os.path.join(os.path.relpath(MSL), n) for n in extra)
    if stale:
        sys.exit("the compiled shaders differ from their sources; run python3 compiler/std/ui/shaders/build.py:\n  " + "\n  ".join(stale))
    print("the compiled shaders match their sources ({})".format(tools))


if __name__ == "__main__":
    main()
