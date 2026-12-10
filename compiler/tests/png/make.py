"""Writes the PNG files png.rs is tested on, and the pixels each should give.

Every colour type at every bit depth PNG allows, with and without transparency, some
interlaced; their rows use each of the five filters, and their data each kind of deflate
block (stored, fixed codes, dynamic codes). The pixels to expect, NAME.rgba, are what
ImageMagick reads from each file, as 8-bit RGBA, so the decoder is checked against another.

    python3 compiler/tests/png/make.py      # needs ImageMagick's `convert`
"""

import os
import random
import struct
import subprocess
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
W, H = 13, 11
ADAM7 = [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)]


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)


def paeth(a, b, c):
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    return a if pa <= pb and pa <= pc else (b if pb <= pc else c)


def filtered(rows, bpp, start, only=None):
    """Each row with a filter byte, the filters taken in turn from `start`, or all `only`."""
    out = b""
    prev = bytes(len(rows[0])) if rows else b""
    for i, row in enumerate(rows):
        kind = (start + i) % 5 if only is None else only
        f = bytearray()
        for x in range(len(row)):
            a = row[x - bpp] if x >= bpp else 0
            b = prev[x]
            c = prev[x - bpp] if x >= bpp else 0
            pred = [0, a, b, (a + b) // 2, paeth(a, b, c)][kind]
            f.append((row[x] - pred) & 0xFF)
        out += bytes([kind]) + bytes(f)
        prev = row
    return out


def pack(samples, depth):
    """One row of samples, packed at `depth` bits."""
    if depth == 16:
        return b"".join(struct.pack(">H", s) for s in samples)
    if depth == 8:
        return bytes(samples)
    out, acc, n = bytearray(), 0, 0
    for s in samples:
        acc = (acc << depth) | s
        n += depth
        if n == 8:
            out.append(acc)
            acc, n = 0, 0
    if n:
        out.append(acc << (8 - n))
    return bytes(out)


NOISE = {}


def pixel(x, y):
    """The picture, as fractions: red, green, blue, alpha. With NOISE, each is one of four
    levels at random, which gives the Paeth filter many ties to break."""
    if "on" in NOISE:
        rng = random.Random(x * 1000 + y)
        return tuple(rng.choice([0, 1 / 3, 2 / 3, 1]) for _ in range(4))
    r = x / (W - 1)
    g = y / (H - 1)
    b = ((x * 3 + y * 5) % 7) / 6
    a = 0.0 if (x + y) % 6 == 0 else ((x * y) % 5 + 1) / 5
    return r, g, b, a


def samples(color, depth, x, y, palette):
    top = (1 << depth) - 1
    r, g, b, a = pixel(x, y)
    q = lambda v: round(v * top)
    grey = (r + g + b) / 3
    if color == 0:
        return [q(grey)]
    if color == 2:
        return [q(r), q(g), q(b)]
    if color == 3:
        return [(x * 7 + y * 3) % len(palette)]
    if color == 4:
        return [q(grey), q(a)]
    return [q(r), q(g), q(b), q(a)]


def write(name, color, depth, interlaced=False, trns=False, mode="dynamic", start=0, only=None):
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}[color]
    bpp = max(1, channels * depth // 8)
    palette = []
    if color == 3:
        n = min(1 << depth, 12)
        palette = [((i * 53) % 256, (i * 101) % 256, (i * 29 + 40) % 256) for i in range(n)]
    passes = ADAM7 if interlaced else [(0, 0, 1, 1)]
    raw = b""
    for (x0, y0, dx, dy) in passes:
        xs = list(range(x0, W, dx))
        ys = list(range(y0, H, dy))
        if not xs or not ys:
            continue
        rows = []
        for y in ys:
            row = []
            for x in xs:
                row += samples(color, depth, x, y, palette)
            rows.append(pack(row, depth))
        raw += filtered(rows, bpp, start, only)
    if mode == "stored":
        data = zlib.compress(raw, 0)
    elif mode == "fixed":
        c = zlib.compressobj(9, zlib.DEFLATED, 15, 9, zlib.Z_FIXED)
        data = c.compress(raw) + c.flush()
    else:
        data = zlib.compress(raw, 9)
    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, depth, color, 0, 0, 1 if interlaced else 0))
    if color == 3:
        png += chunk(b"PLTE", b"".join(bytes(p) for p in palette))
        if trns:
            png += chunk(b"tRNS", bytes((i * 40) % 256 for i in range(len(palette) - 1)))
    elif trns and color == 0:
        png += chunk(b"tRNS", struct.pack(">H", samples(0, depth, 1, 2, [])[0]))
    elif trns and color == 2:
        png += chunk(b"tRNS", struct.pack(">HHH", *samples(2, depth, 1, 2, [])))
    # The data in two chunks, as encoders that write in pieces leave it.
    half = len(data) // 2
    png += chunk(b"tEXt", b"Comment\0skipped") + chunk(b"IDAT", data[:half]) + chunk(b"IDAT", data[half:])
    png += chunk(b"IEND", b"")
    path = os.path.join(HERE, name + ".png")
    with open(path, "wb") as f:
        f.write(png)
    rgba = subprocess.run(["convert", path, "-depth", "8", "RGBA:-"], check=True, capture_output=True).stdout
    assert len(rgba) == W * H * 4, (name, len(rgba))
    with open(os.path.join(HERE, name + ".rgba"), "wb") as f:
        f.write(rgba)


def main():
    for old in os.listdir(HERE):
        if old.endswith(".png") or old.endswith(".rgba"):
            os.remove(os.path.join(HERE, old))
    k = 0
    modes = ["dynamic", "fixed", "stored"]
    for depth in [1, 2, 4, 8, 16]:
        write(f"grey{depth}", 0, depth, mode=modes[k % 3], start=k)
        k += 1
    write("grey8_key", 0, 8, trns=True, start=1)
    write("grey16_key_interlaced", 0, 16, trns=True, interlaced=True, start=2)
    write("grey2_interlaced", 0, 2, interlaced=True, mode="fixed", start=3)
    for depth in [8, 16]:
        write(f"rgb{depth}", 2, depth, mode=modes[k % 3], start=k)
        write(f"rgb{depth}_key", 2, depth, trns=True, start=k + 1)
        write(f"grey_alpha{depth}", 4, depth, mode=modes[(k + 1) % 3], start=k + 2)
        write(f"rgba{depth}", 6, depth, mode=modes[(k + 2) % 3], start=k + 3)
        write(f"rgba{depth}_interlaced", 6, depth, interlaced=True, start=k + 4)
        k += 1
    for depth in [1, 2, 4, 8]:
        write(f"palette{depth}", 3, depth, mode=modes[k % 3], start=k)
        write(f"palette{depth}_alpha", 3, depth, trns=True, start=k + 1)
        k += 1
    write("palette4_alpha_interlaced", 3, 4, trns=True, interlaced=True, mode="stored", start=4)
    NOISE["on"] = True
    for f, kind in enumerate(["none", "sub", "up", "average", "paeth"]):
        write(f"noise_{kind}", 6, 8, only=f)
        write(f"noise16_{kind}", 6, 16, only=f)
    write("noise_grey4_paeth", 0, 4, only=4)


main()
