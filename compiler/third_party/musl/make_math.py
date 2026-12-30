#!/usr/bin/env python3
"""Writes compiler/src/runtime_math.h, the functions of `math` that C libraries work out
differently, from the sources of musl.

    python3 make_math.py musl-1.2.4.tar.gz ../../src/runtime_math.h

The archive is https://musl.libc.org/releases/musl-1.2.4.tar.gz; its SHA-256 is checked. The code
is unchanged but for names: everything gets the prefix `uni_m_`, and what a file defines for itself
(constants, tables, macros) the file's name too, so that all of them fit in one file.
"""

import hashlib
import re
import sys
import tarfile

SHA256 = "7a35eae33d5372a7c0da1188de798726f68825513b7ae3ebe97aaaa52114f039"
ROOT = "musl-1.2.4/src/"
# In the order they need each other.
FILES = [
    "exp_data", "log_data", "pow_data",
    "__math_xflow", "__math_uflow", "__math_oflow", "__math_divzero", "__math_invalid",
    "scalbn", "__sin", "__cos", "__tan", "__rem_pio2_large", "__rem_pio2",
    "sin", "cos", "tan", "atan", "atan2", "exp", "log", "pow",
]
# The functions and tables one file has for another, or for uni.
SHARED = [
    "__exp_data", "__log_data", "__pow_log_data", "__math_xflow", "__math_uflow", "__math_oflow",
    "__math_divzero", "__math_invalid", "scalbn", "__sin", "__cos", "__tan", "__rem_pio2_large",
    "__rem_pio2", "sin", "cos", "tan", "atan", "atan2", "exp", "log", "pow",
]

PUBLIC = ["sin", "cos", "tan", "atan2", "exp", "log", "pow"]

HEAD = """/* `math.sin`, `cos`, `tan`, `atan2`, `exp`, `ln` and `pow`: the same result, to the last bit, on
 * every system. C libraries round these differently: macOS's `tan` differs from Linux's in four of
 * ten arguments. Included in a program that uses one of them.
 *
 * Written by third_party/musl/make_math.py from musl 1.2.4 (MIT, third_party/musl/COPYRIGHT): do
 * not change it here. The code for `exp`, `log` and `pow` is Arm's (MIT), the rest FreeBSD's msun,
 * by Sun Microsystems; their notices are kept below. It uses no fused multiply-add, which not every
 * processor has and which rounds once where two operations round twice.
 */
#include <float.h>
#ifndef UNI_MATH /* a program built in parts has these once, in the runtime's object file */
#define UNI_MATH UNI_UNUSED static
#endif
#define uni_m_bits(f) ((union { double d; uint64_t i; }){(f)}).i
#define uni_m_double(b) ((union { uint64_t i; double d; }){(b)}).d
UNI_UNUSED static inline double uni_m_barrier(double x) {
    volatile double y = x;
    return y;
}
UNI_UNUSED static inline void uni_m_force(double x) {
    volatile double y = x;
    (void)y;
}
"""


def words(text, names):
    """`text` with each whole word of `names` replaced by what it stands for."""
    if not names:
        return text
    pattern = r"\b(" + "|".join(sorted(map(re.escape, names), key=len, reverse=True)) + r")\b"
    return re.sub(pattern, lambda m: names[m.group(1)], text)


def cut(text, start, end):
    """Leaves the lines from the one matching `start` to the one matching `end` out."""
    out, inside = [], False
    for line in text.split("\n"):
        if re.match(start, line):
            inside = True
        if not inside:
            out.append(line)
        if inside and re.match(end, line):
            inside = False
    return "\n".join(out)


def choose(text, conditions):
    """Takes one side of the `#if`s in `conditions`, as the preprocessor would."""
    out, stack = [], []
    for line in text.split("\n"):
        d = line.strip()
        if d.startswith("#if"):
            known = conditions.get(d)
            stack.append([known, known])
            if known is not None:
                continue
        elif d.startswith("#else") and stack[-1][0] is not None:
            stack[-1][1] = not stack[-1][1]
            continue
        elif d.startswith("#elif") and stack[-1][0] is not None:
            stack[-1][0] = stack[-1][1] = False  # the side before it was taken
            continue
        elif d.startswith("#endif"):
            if stack.pop()[0] is not None:
                continue
        if all(on is not False for _, on in stack):
            out.append(line)
    assert not stack
    return "\n".join(out)


CONDITIONS = {
    "#if TOINT_INTRINSICS": False,
    "#if __FP_FAST_FMA": False,
    "#if !__FP_FAST_FMA": True,
    "#if WANT_ROUNDING": True,
    "#if WANT_SNAN": False,
    "#if EXP_USE_TOINT_NARROW": False,
    "#if LDBL_MAX_EXP > 1024": False,
    "#if FLT_EVAL_METHOD==0 || FLT_EVAL_METHOD==1": True,
    "#if N == 64": False,
    "#if N == 128": True,
}


def main():
    archive, target = sys.argv[1:]
    data = open(archive, "rb").read()
    assert hashlib.sha256(data).hexdigest() == SHA256, "not musl-1.2.4.tar.gz"
    with tarfile.open(archive) as tar:
        def read(name):
            return tar.extractfile(ROOT + name).read().decode()

        sources = {f: read(f"math/{f}.c") for f in FILES}
        headers = {h: read(f"math/{h}.h") for h in ["exp_data", "log_data", "pow_data"]}
        libm = read("internal/libm.h")

    shared = {n: "uni_m_" + (n.lstrip("_") + "_reduced" if n in ("__sin", "__cos", "__tan") else n.lstrip("_")) for n in SHARED}
    macros = "\n".join(
        m.group(0)
        for m in re.finditer(r"^#define (?:EXTRACT_WORDS|GET_HIGH_WORD|GET_LOW_WORD|INSERT_WORDS|SET_LOW_WORD)\((?:.*\\\n)*.*$", libm, re.M)
    )
    helpers = {
        "asuint64": "uni_m_bits", "asdouble": "uni_m_double", "double_t": "double", "eval_as_double": "",
        "fp_barrier": "uni_m_barrier", "fp_force_eval": "uni_m_force", "FORCE_EVAL": "uni_m_force",
        "predict_true": "!!", "predict_false": "!!", "hidden": "", "issignaling_inline": "0 && ", "WANT_ROUNDING": "1",
        "EXTRACT_WORDS": "UNI_M_EXTRACT_WORDS", "GET_HIGH_WORD": "UNI_M_GET_HIGH_WORD",
        "GET_LOW_WORD": "UNI_M_GET_LOW_WORD", "INSERT_WORDS": "UNI_M_INSERT_WORDS",
        "SET_LOW_WORD": "UNI_M_SET_LOW_WORD", "__u": "bits",
    }
    out = [HEAD, words(macros, helpers), ""]
    for f in FILES:
        text = sources[f]
        if f in headers:
            struct = re.search(r"^extern hidden const (struct \w+ \{.*?^\}) \w+;", choose(headers[f], CONDITIONS), re.M | re.S).group(1)
            defines = re.findall(r"^#define (?:EXP|EXP2|LOG|POW_LOG)_\w+ .*$", headers[f], re.M)
            text = choose(text, CONDITIONS)
            text = re.sub(r"^#define N .*\n", "", text, flags=re.M)
            text = re.sub(r"^const struct", "static const struct", text, flags=re.M)
            body = "\n".join(defines) + "\n" + struct + ";\n" + text
            names = {n: "UNI_M_" + n for n in re.findall(r"#define (\w+)", body)}
            names.update({"exp_data": "uni_m_exp_table", "log_data": "uni_m_log_table", "pow_log_data": "uni_m_pow_log_table"})
            table_names = {k: v for k, v in names.items() if k.isupper() or k.startswith(("EXP", "LOG", "POW"))}
            shared.update({k: v for k, v in table_names.items() if k != "N"})
            body = words(words(body, names), shared)
            body = re.sub(r"\bN\b", f"(1 << UNI_M_{ {'exp_data': 'EXP', 'log_data': 'LOG', 'pow_data': 'POW_LOG'}[f] }_TABLE_BITS)", body)
        else:
            body = choose(text, CONDITIONS)
            own = re.findall(r"^#\s*define (\w+)", body, re.M)
            for m in re.finditer(r"^static (?:inline |const )*\w+\s+(\w+)\s*[\[(]", body, re.M):
                own.append(m.group(1))
            for m in re.finditer(r"^static const double[^;]*?;", body, re.M | re.S):
                own += re.findall(r"^(?:static const double )?(\w+)(?:\[\])?\s*=", m.group(0), re.M)
            short = f.lstrip("_") + ("_reduced" if f in ("__sin", "__cos", "__tan") else "")
            names = {n: f"uni_m_{short}_{n}" for n in own}
            body = words(body, {**shared, **helpers, **names})
            body = re.sub(r"^(double|int) (uni_m_)", r"UNI_UNUSED static \1 \2", body, flags=re.M)
            if f in PUBLIC:
                body = body.replace(f"UNI_UNUSED static double uni_m_{f}(", f"UNI_MATH double uni_m_{f}(")
            for n in dict.fromkeys(re.findall(r"^#\s*define (\w+)", body, re.M)):
                body = body.rstrip("\n") + f"\n#undef {n}"
        body = re.sub(r"^#include .*\n", "", body, flags=re.M)
        body = body.replace("\t", "    ")
        out.append(re.sub(r"\n{3,}", "\n\n", body).strip("\n") + "\n")
    text = "\n".join(out)
    text = "\n".join(line.rstrip() for line in text.split("\n"))
    open(target, "w").write(text.rstrip("\n") + "\n")


main()
