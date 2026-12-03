#!/usr/bin/env python3
"""Writes compiler/std/unicode/tables.uni, the property tables of `std/unicode.uni`, from the
Unicode Character Database of a pinned Unicode version.

    python3 compiler/std/unicode/gen/gen_tables.py [--ucd DIR]

The UCD files are downloaded into compiler/target/ucd-VERSION (or read from --ucd), from
www.unicode.org, or from the unicodetools repository at a pinned commit when unicode.org cannot
be reached; either way each file must have the SHA-256 written below, so the tables are the same
wherever they are made. The output is deterministic and formatted as `uni fmt` formats it.

Each property is a three-level lookup table (a trie): the code point's top bits pick a block of
the second level, its middle bits a block of data, its low bits the value. Equal blocks are kept
once, and the split points are chosen per table to make it smallest.
"""

import argparse
import hashlib
import os
import sys
import urllib.request

VERSION = "18.0.0"
UNICODE_ORG = "https://www.unicode.org/Public/" + VERSION + "/ucd"
MIRROR = ("https://raw.githubusercontent.com/unicode-org/unicodetools/"
          "013a5971c6dd7b2129a4048a58a0db38d289f2dd/unicodetools/data/ucd/" + VERSION)

FILES = {
    "extracted/DerivedGeneralCategory.txt": "d6b151d2d40ee9b1876d26f417980f45ffae47b6055ccf7203cb31f07a030f94",
    "extracted/DerivedBidiClass.txt": "d9e23222522551348ea1ccfbb4f62efbf98982afb95840f8959c08ed992c5607",
    "LineBreak.txt": "ae8cf1970c73f3f1a12d77852df96c4b2b1723ca8b388e36bb5739250c6849de",
    "EastAsianWidth.txt": "a0cf29eacd00cfcaec4381c6b7c281685f18dbb4e7ff82b4076ccb342ca839aa",
    "Scripts.txt": "0071fd81b6aeae25f6e8bce8efec3066a6476a91b49bdb2f52dc76e817862a6a",
    "auxiliary/GraphemeBreakProperty.txt": "0839dcb79e4ac639ecd538b1abf7c9d22e3f9dd265b7e182d33627aa4d75b45a",
    "auxiliary/WordBreakProperty.txt": "8dbfa17063e11084201f33c3e76d485d3b9166930c71db8e39ed1c9234171aec",
    "auxiliary/SentenceBreakProperty.txt": "0ac10c9d6dca3b33ac695ff0968f26356465a51626950c463b3dce8fa07e61cc",
    "emoji/emoji-data.txt": "80d00f8e616a0ef27fd6b8de3b758c06383b5d917e2977709578e68baf733bf1",
    "DerivedCoreProperties.txt": "09c928886a178fcafd93c29e4bd59073a058e5a100b716d425cb563ab50f68c9",
    "BidiBrackets.txt": "4b3b62e4a14b84ee752808c810c602534921c09a4a1bf78cfbee566d66c125b3",
    "BidiMirroring.txt": "cd54810ebf52f0e61a730c8b9cb25975de6c85f6d788a559b416afd548923fd6",
    "PropertyValueAliases.txt": "06c4c8eaf7b0bf34abe73b113da1215bd784ac254d4c223600b90267caa4bbbd",
}

N = 0x110000

# The values of each property, in the order the tables number them. `std/unicode.uni` names
# the same numbers.
GCB = ["Other", "CR", "LF", "Control", "Extend", "ZWJ", "Regional_Indicator", "Prepend",
       "SpacingMark", "L", "V", "T", "LV", "LVT"]
INCB = ["None", "Linker", "Consonant", "Extend"]
WB = ["Other", "CR", "LF", "Newline", "Extend", "ZWJ", "Regional_Indicator", "Format",
      "Katakana", "Hebrew_Letter", "ALetter", "Single_Quote", "Double_Quote", "MidNumLet",
      "MidLetter", "MidNum", "Numeric", "ExtendNumLet", "WSegSpace"]
SB = ["Other", "CR", "LF", "Extend", "Sep", "Format", "Sp", "Lower", "Upper", "OLetter",
      "Numeric", "ATerm", "STerm", "Close", "SContinue"]
# Line_Break after LB1's default resolution (AI, SG, XX and SA other than marks are AL; SA marks
# are CM), with QU split by General_Category into Pi, Pf and the rest.
LB = ["XX_UNUSED", "BK", "CR", "LF", "NL", "SP", "ZW", "WJ", "GL", "CM", "ZWJ", "AL", "BA", "BB",
      "B2", "CB", "CJ", "CL", "CP", "EB", "EM", "EX", "H2", "H3", "HH", "HL", "HY", "ID", "IN",
      "IS", "JL", "JT", "JV", "NS", "NU", "OP", "PO", "PR", "QU", "QU_PI", "QU_PF", "RI", "SY",
      "AK", "AP", "AS", "VF", "VI"]
BIDI = ["L", "R", "AL", "EN", "ES", "ET", "AN", "CS", "NSM", "BN", "B", "S", "WS", "ON", "LRE",
        "LRO", "RLE", "RLO", "PDF", "LRI", "RLI", "FSI", "PDI"]
BIDI_LONG = {"Left_To_Right": "L", "Right_To_Left": "R", "Arabic_Letter": "AL",
             "European_Number": "EN", "European_Separator": "ES", "European_Terminator": "ET",
             "Arabic_Number": "AN", "Common_Separator": "CS", "Nonspacing_Mark": "NSM",
             "Boundary_Neutral": "BN", "Paragraph_Separator": "B", "Segment_Separator": "S",
             "White_Space": "WS", "Other_Neutral": "ON"}
GC = ["Lu", "Ll", "Lt", "Lm", "Lo", "Mn", "Mc", "Me", "Nd", "Nl", "No", "Pc", "Pd", "Ps", "Pe",
      "Pi", "Pf", "Po", "Sm", "Sc", "Sk", "So", "Zs", "Zl", "Zp", "Cc", "Cf", "Cs", "Co", "Cn"]
EAW = ["N", "A", "H", "W", "F", "Na"]


def fetch(cache, rel):
    path = os.path.join(cache, rel)
    want = FILES[rel]
    if os.path.exists(path):
        with open(path, "rb") as f:
            if hashlib.sha256(f.read()).hexdigest() == want:
                return path
    os.makedirs(os.path.dirname(path), exist_ok=True)
    errors = []
    for base in (UNICODE_ORG, MIRROR):
        url = base + "/" + rel
        try:
            with urllib.request.urlopen(url, timeout=60) as r:
                data = r.read()
        except Exception as e:  # noqa: BLE001 - any failure moves on to the next source
            errors.append("%s: %s" % (url, e))
            continue
        got = hashlib.sha256(data).hexdigest()
        if got != want:
            errors.append("%s: SHA-256 %s, not %s" % (url, got, want))
            continue
        with open(path, "wb") as f:
            f.write(data)
        return path
    sys.exit("cannot fetch %s:\n  %s" % (rel, "\n  ".join(errors)))


def records(path):
    """The (first, last, fields) of each data line, and the @missing lines' too, in order."""
    out = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            missing = line.startswith("# @missing:")
            if missing:
                line = line[len("# @missing:"):]
            line = line.split("#", 1)[0].strip()
            if not line:
                continue
            fields = [x.strip() for x in line.split(";")]
            r = fields[0].split("..")
            first = int(r[0], 16)
            last = int(r[-1], 16)
            out.append((first, last, fields[1:], missing))
    return out


def prop(path, default, index=0, values=None, want=None):
    """A list with each code point's value of the property in field `index`: @missing lines
    first, then data lines. With `want`, only lines whose fields start with it count."""
    t = [default] * N
    recs = records(path)
    for first, last, fields, missing in recs:
        if missing and (want is None or fields[:len(want)] == want):
            v = fields[len(want or [])]
            for c in range(first, last + 1):
                t[c] = v
    for first, last, fields, missing in recs:
        if missing:
            continue
        if want is not None:
            if fields[:len(want)] != want:
                continue
            v = fields[len(want)] if len(fields) > len(want) else True
        else:
            v = fields[index]
        for c in range(first, last + 1):
            t[c] = v
    return t


def trie(values):
    """The smallest three-level table for `values` (small integers, one per code point)."""
    best = None
    for s2 in range(4, 9):
        for s1 in range(s2 + 2, 14):
            # Data blocks of 2^s2 values.
            blocks = {}
            data = []
            index2_full = []
            for b in range(N >> s2):
                blk = tuple(values[b << s2:(b + 1) << s2])
                if blk not in blocks:
                    blocks[blk] = len(blocks)
                    data.extend(blk)
                index2_full.append(blocks[blk])
            # Second-level blocks of 2^(s1 - s2) entries.
            per = 1 << (s1 - s2)
            blocks2 = {}
            index2 = []
            index1 = []
            for b in range(N >> s1):
                blk = tuple(index2_full[b * per:(b + 1) * per])
                if blk not in blocks2:
                    blocks2[blk] = len(blocks2)
                    index2.extend(blk)
                index1.append(blocks2[blk])
            w1 = 1 if max(index1) < 256 else 2
            w2 = 1 if max(index2) < 256 else 2
            size = len(index1) * w1 + len(index2) * w2 + len(data)
            if best is None or size < best[0]:
                best = (size, s1, s2, index1, index2, data, w1, w2)
    return best


def uint(width):
    return "u8" if width == 1 else "u16"


def array(name, ty, values, per_line=24):
    lines = ["const %s: [%s; %d] = [" % (name, ty, len(values))]
    for i in range(0, len(values), per_line):
        lines.append("    " + ", ".join(str(v) for v in values[i:i + per_line]) + ",")
    lines.append("]")
    return "\n".join(lines)


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    std = os.path.dirname(here)
    compiler = os.path.dirname(os.path.dirname(std))
    ap = argparse.ArgumentParser()
    ap.add_argument("--ucd", default=os.path.join(compiler, "target", "ucd-" + VERSION))
    ap.add_argument("-o", default=os.path.join(std, "tables.uni"))
    args = ap.parse_args()
    f = {rel: fetch(args.ucd, rel) for rel in FILES}

    gc = prop(f["extracted/DerivedGeneralCategory.txt"], "Cn")
    ea = prop(f["EastAsianWidth.txt"], "N")
    bidi = [BIDI_LONG.get(v, v) for v in prop(f["extracted/DerivedBidiClass.txt"], "L")]
    lb = prop(f["LineBreak.txt"], "XX")
    gcb = prop(f["auxiliary/GraphemeBreakProperty.txt"], "Other")
    wb = prop(f["auxiliary/WordBreakProperty.txt"], "Other")
    sb = prop(f["auxiliary/SentenceBreakProperty.txt"], "Other")
    sc = prop(f["Scripts.txt"], "Unknown")
    ext = prop(f["emoji/emoji-data.txt"], False, want=["Extended_Pictographic"])
    incb = prop(f["DerivedCoreProperties.txt"], "None", want=["InCB"])

    # Scripts: Common, Inherited and Unknown first, then the rest by name.
    tags = {}
    with open(f["PropertyValueAliases.txt"], encoding="utf-8") as fh:
        for line in fh:
            parts = [x.strip() for x in line.split("#", 1)[0].split(";")]
            if len(parts) >= 3 and parts[0] == "sc":
                tags[parts[2]] = parts[1]
    used = sorted(set(sc) - {"Common", "Inherited", "Unknown"})
    scripts = ["Common", "Inherited", "Unknown"] + used
    script_id = {s: i for i, s in enumerate(scripts)}

    def lb_class(c):
        v = lb[c]
        if v in ("AI", "SG", "XX"):
            return "AL"
        if v == "SA":
            return "CM" if gc[c] in ("Mn", "Mc") else "AL"
        if v == "QU":
            return {"Pi": "QU_PI", "Pf": "QU_PF"}.get(gc[c], "QU")
        return v

    gb_t = [GCB.index(gcb[c]) | INCB.index(incb[c]) << 4 | (1 << 6 if ext[c] else 0) for c in range(N)]
    wb_t = [WB.index(wb[c]) | (1 << 5 if ext[c] else 0) for c in range(N)]
    sb_t = [SB.index(sb[c]) for c in range(N)]
    lb_t = [LB.index(lb_class(c)) | (1 << 6 if ea[c] in ("F", "W", "H") else 0) | (1 << 7 if ext[c] and gc[c] == "Cn" else 0) for c in range(N)]
    bidi_t = [BIDI.index(bidi[c]) for c in range(N)]
    gcea_t = [GC.index(gc[c]) | EAW.index(ea[c]) << 5 for c in range(N)]
    sc_t = [script_id[sc[c]] for c in range(N)]

    brackets = []
    for first, _, fields, missing in records(f["BidiBrackets.txt"]):
        if not missing:
            brackets.append((first, int(fields[0], 16), fields[1] == "o"))
    mirrors = []
    for first, _, fields, missing in records(f["BidiMirroring.txt"]):
        if not missing:
            mirrors.append((first, int(fields[0], 16)))

    out = []
    w = out.append
    w("// Generated by compiler/std/unicode/gen/gen_tables.py from the Unicode Character Database,")
    w("// version %s. Do not edit: change the generator and run it again." % VERSION)
    w("")
    w("/// The version of the Unicode Character Database the module's tables and rules follow.")
    w("pub const UNICODE_VERSION = \"%s\"" % VERSION)
    sizes = []

    def table(name, values, doc):
        size, s1, s2, i1, i2, data, w1, w2 = trie(values)
        sizes.append((name, size + 128))
        w("")
        w("// %s: %d bytes, with the ASCII table." % (doc, size + 128))
        w("fn %s_value(c: u32): u8 {" % name.lower())
        w("    // The table has an entry for every code point, so no index is out of bounds.")
        w("    unsafe {")
        w("        if c < 128 {")
        w("            return %s_ASCII.get_unchecked(c as i64)" % name)
        w("        }")
        w("        const a = %s_INDEX1.get_unchecked((c >> %d) as i64) as i64" % (name, s1))
        w("        const b = %s_INDEX2.get_unchecked(a << %d | ((c >> %d) & %d) as i64) as i64" % (name, s1 - s2, s2, (1 << (s1 - s2)) - 1))
        w("        return %s_DATA.get_unchecked(b << %d | (c & %d) as i64)" % (name, s2, (1 << s2) - 1))
        w("    }")
        w("}")
        w("")
        w(array(name + "_ASCII", "u8", values[:128]))
        w(array(name + "_INDEX1", uint(w1), i1))
        w(array(name + "_INDEX2", uint(w2), i2))
        w(array(name + "_DATA", "u8", data))
        # Check the table against the values it holds.
        for c in range(N):
            assert data[i2[(i1[c >> s1] << (s1 - s2)) | ((c >> s2) & ((1 << (s1 - s2)) - 1))] << s2 | (c & ((1 << s2) - 1))] == values[c]

    table("GB", gb_t, "Grapheme_Cluster_Break in bits 0-3, Indic_Conjunct_Break in 4-5, Extended_Pictographic in 6")
    table("WB", wb_t, "Word_Break in bits 0-4, Extended_Pictographic in 5")
    table("SB", sb_t, "Sentence_Break")
    table("LB", lb_t, "Line_Break as LB1 resolves it in bits 0-5; East_Asian_Width F, W or H in 6; unassigned Extended_Pictographic in 7")
    table("BIDI", bidi_t, "Bidi_Class")
    table("GCEA", gcea_t, "General_Category in bits 0-4, East_Asian_Width in 5-7")
    table("SC", sc_t, "Script")

    w("")
    w("// Bidi_Paired_Bracket: each bracket, sorted, with its pair; bit 31 of the pair is set for an opening one.")
    w(array("BRACKET_FROM", "u32", [b[0] for b in brackets], 12))
    w(array("BRACKET_TO", "u32", [b[1] | (1 << 31 if b[2] else 0) for b in brackets], 12))
    w("")
    w("// Bidi_Mirroring_Glyph: each code point that has one, sorted, with its mirror.")
    w(array("MIRROR_FROM", "u32", [m[0] for m in mirrors], 12))
    w(array("MIRROR_TO", "u32", [m[1] for m in mirrors], 12))
    w("")
    w("// Scripts: their ISO 15924 codes and their names, by the numbers of the SC table.")
    w("const SCRIPT_TAGS: [str; %d] = [" % len(scripts))
    for i in range(0, len(scripts), 12):
        w("    " + ", ".join('"%s"' % tags[s] for s in scripts[i:i + 12]) + ",")
    w("]")
    w("const SCRIPT_NAMES: [str; %d] = [" % len(scripts))
    for i in range(0, len(scripts), 6):
        w("    " + ", ".join('"%s"' % s for s in scripts[i:i + 6]) + ",")
    w("]")
    w("")
    w("/// A writing system, as the Unicode Script property names it. `script` gives a character's,")
    w("/// and `script_runs` splits text by them. `tag()` is its ISO 15924 code, as HarfBuzz and")
    w("/// OpenType take it, and `name()` its Unicode name.")
    w("pub enum Script {")
    for s in scripts:
        w("    " + s.replace("_", ""))
    w("")
    w("    /// The ISO 15924 code, such as `\"Latn\"` or `\"Arab\"`.")
    w("    pub fn tag(self): str {")
    w("        return SCRIPT_TAGS[script_number(self)]")
    w("    }")
    w("")
    w("    /// The name the Unicode Character Database gives it, such as `\"Latin\"` or `\"Old_Italic\"`.")
    w("    pub fn name(self): str {")
    w("        return SCRIPT_NAMES[script_number(self)]")
    w("    }")
    w("}")
    w("")
    w("fn script_number(s: Script): i64 {")
    w("    return match s {")
    for i, s in enumerate(scripts):
        w("        %s => %d" % (s.replace("_", ""), i))
    w("    }")
    w("}")
    w("")
    w("fn script_from(n: u8): Script {")
    w("    return match n {")
    for i, s in enumerate(scripts):
        if i == len(scripts) - 1:
            w("        _ => %s" % s.replace("_", ""))
        else:
            w("        %d => %s" % (i, s.replace("_", "")))
    w("    }")
    w("}")
    text = "\n".join(out) + "\n"
    with open(args.o, "w", encoding="utf-8") as fh:
        fh.write(text)
    total = sum(s for _, s in sizes)
    for name, size in sizes:
        print("%-5s %7d bytes" % (name, size))
    print("tables %d bytes, %d brackets, %d mirrors, %d scripts; wrote %s" % (total, len(brackets), len(mirrors), len(scripts), args.o))


if __name__ == "__main__":
    main()
