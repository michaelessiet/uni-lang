"""Writes the WebP files std_image_webp.uni decodes, and what libwebp decodes each to.

Each NAME.webp is a small picture (gradients, hard edges, saturated colours and noise, at a size
that is not a whole number of macroblocks) saved by Pillow, or by ImageMagick for the encoder
settings Pillow does not reach (the simple loop filter, sharpness, one segment, each alpha
filter, raw alpha), and one animation put together here from images Pillow encodes, for frame
settings neither writes. Neither writes a lossy image of more than one partition. NAME.png beside it is the same file decoded by
Pillow, which uses libwebp's animation decoder for every WebP file: RGBA, not premultiplied,
with the frames of an animation stacked from the top. The decoder must give those pixels
exactly. Run it from anywhere; it needs Pillow and ImageMagick's `convert`:

    python3 -I compiler/tests/webp/make.py
"""

import io
import os
import random
import subprocess

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
W, H = 45, 37


def picture(seed=7, w=W, h=H):
    rng = random.Random(seed)
    img = Image.new("RGB", (w, h))
    px = img.load()
    for y in range(h):
        for x in range(w):
            r = x * 255 // max(1, w - 1)
            g = y * 255 // max(1, h - 1)
            b = (x * 7 + y * 13 + seed * 31) % 256
            if 10 <= x < 22 and 8 <= y < 20:
                r, g, b = 255, 0, 40
            if (x - 32) ** 2 + (y - 26) ** 2 < 60:
                r, g, b = 20, 230, 255
            n = rng.randint(-12, 12)
            px[x, y] = tuple(max(0, min(255, c + n)) for c in (r, g, b))
    return img


def with_alpha(img, kind):
    """The picture with an alpha channel that suits each of the alpha filters."""
    w, h = img.size
    a = Image.new("L", (w, h))
    px = a.load()
    rng = random.Random(3)
    columns = random.Random(5)
    stripes = [columns.randint(0, 255) for _ in range(w)]
    for y in range(h):
        for x in range(w):
            if kind == "rows":
                v = (y * 37) % 256
            elif kind == "columns":
                v = (x * 41) % 256
            elif kind == "ramp":
                v = (x * 5 + y * 3) % 256
            elif kind == "noise":
                v = rng.randint(0, 255)
            elif kind == "stripes":
                v = (stripes[x] + y * 3) % 256
            else:
                v = 0 if (x - 20) ** 2 + (y - 18) ** 2 < 120 else 255 - x * 2
            px[x, y] = v
    out = img.convert("RGBA")
    out.putalpha(a)
    return out


def magick(img, name, **defines):
    src = os.path.join(HERE, name + ".src.png")
    img.save(src)
    args = ["convert", src, "-quality", str(defines.pop("quality", 80))]
    for k, v in defines.items():
        args += ["-define", "webp:%s=%s" % (k.replace("_", "-"), v)]
    args.append(os.path.join(HERE, name + ".webp"))
    subprocess.run(args, check=True)
    os.remove(src)


def reference(name):
    """Decodes NAME.webp with Pillow, every frame, into NAME.png."""
    im = Image.open(os.path.join(HERE, name + ".webp"))
    frames = []
    for i in range(getattr(im, "n_frames", 1)):
        im.seek(i)
        frames.append(im.convert("RGBA"))
    w, h = frames[0].size
    out = Image.new("RGBA", (w, h * len(frames)))
    for i, f in enumerate(frames):
        out.paste(f, (0, h * i))
    out.save(os.path.join(HERE, name + ".png"))


def animation(lossless_every=0):
    frames = []
    for i in range(5):
        img = picture(seed=i + 1).convert("RGBA")
        px = img.load()
        for y in range(H):
            for x in range(W):
                r, g, b, _ = px[x, y]
                # A moving square on a background that stays, partly transparent.
                inside = 4 + 6 * i <= x < 18 + 6 * i and 5 + 3 * i <= y < 17 + 3 * i
                if not inside and i > 0:
                    r, g, b = picture(seed=1).getpixel((x, y))
                a = 255 if inside else (120 if x < 8 else 255)
                if 30 <= x < 40 and 2 <= y < 9:
                    a = 0
                px[x, y] = (r, g, b, a)
        frames.append(img)
    return frames


def chunk(tag, payload):
    pad = b"\0" if len(payload) & 1 else b""
    return tag + len(payload).to_bytes(4, "little") + payload + pad


def image_chunks(img, **options):
    """The ALPH, VP8 or VP8L chunks of an image as Pillow encodes it."""
    out = io.BytesIO()
    img.save(out, "WEBP", **options)
    data = out.getvalue()
    at, chunks = 12, b""
    while at + 8 <= len(data):
        tag = data[at:at + 4]
        n = int.from_bytes(data[at + 4:at + 8], "little")
        if tag in (b"ALPH", b"VP8 ", b"VP8L"):
            chunks += chunk(tag, data[at + 8:at + 8 + n])
        at += 8 + n + (n & 1)
    return chunks


def built_animation():
    base = animation()
    # (x, y, width, height, blend, dispose, options) of each frame.
    frames = (
        (0, 0, W, H, False, True, {"quality": 70}),
        (8, 6, 20, 16, True, False, {"lossless": True}),
        (20, 10, 22, 20, True, True, {"quality": 60}),
        (14, 8, 18, 18, True, False, {"lossless": True}),
        (0, 0, 30, 30, False, False, {"quality": 80}),
        (24, 16, 20, 20, True, True, {"lossless": True}),
        (2, 2, 40, 32, True, False, {"quality": 50}),
    )
    body = chunk(b"ANIM", bytes([10, 20, 30, 255]) + (2).to_bytes(2, "little"))
    for i, (x, y, w, h, blend, dispose, options) in enumerate(frames):
        img = base[i % len(base)].crop((x, y, x + w, y + h))
        if i == 2:
            img = img.convert("RGB")
        head = (x // 2).to_bytes(3, "little") + (y // 2).to_bytes(3, "little")
        head += (w - 1).to_bytes(3, "little") + (h - 1).to_bytes(3, "little")
        head += (40 + 10 * i).to_bytes(3, "little") + bytes([(0 if blend else 2) | (1 if dispose else 0)])
        body += chunk(b"ANMF", head + image_chunks(img, **options))
    vp8x = bytes([0x12, 0, 0, 0]) + (W - 1).to_bytes(3, "little") + (H - 1).to_bytes(3, "little")
    data = b"WEBP" + chunk(b"VP8X", vp8x) + body
    with open(os.path.join(HERE, "anim_built.webp"), "wb") as f:
        f.write(b"RIFF" + len(data).to_bytes(4, "little") + data)


def main():
    pic = picture()
    # Lossy, by Pillow: the strong loop filter, four segments, one partition.
    pic.save(os.path.join(HERE, "lossy.webp"), quality=80, method=4)
    pic.save(os.path.join(HERE, "lossy_q5.webp"), quality=5, method=6)
    picture(seed=11, w=200, h=150).save(os.path.join(HERE, "lossy_large.webp"), quality=70)
    picture(seed=5, w=1, h=1).save(os.path.join(HERE, "lossy_1x1.webp"), quality=90)
    picture(seed=5, w=17, h=2).save(os.path.join(HERE, "lossy_17x2.webp"), quality=90)
    # Lossy, by ImageMagick, with what Pillow does not set.
    magick(pic, "lossy_simple", quality=50, filter_type=0, filter_strength=60, filter_sharpness=3, segments=1, partitions=3)
    magick(pic, "lossy_sharp", quality=95, filter_type=1, filter_strength=100, filter_sharpness=7, segments=4, partitions=2, sns_strength=100)
    magick(pic, "lossy_nofilter", quality=60, filter_strength=0, partitions=1)
    # Lossy with alpha: each alpha filter (none, horizontal, vertical, gradient), compressed,
    # and raw.
    for name, kind, filt in (("unfiltered", "circle", 0), ("horizontal", "stripes", 2), ("vertical", "stripes", 1), ("gradient", "circle", 2)):
        magick(with_alpha(pic, kind), "alpha_" + name, quality=75, alpha_filtering=filt, alpha_compression=1)
    magick(with_alpha(pic, "noise"), "alpha_raw", quality=75, alpha_compression=0)
    with_alpha(pic, "circle").save(os.path.join(HERE, "alpha_pillow.webp"), quality=80, alpha_quality=100)
    # Lossless: a photo-like picture with alpha, few colours (a palette, packed), and exact.
    with_alpha(pic, "circle").save(os.path.join(HERE, "lossless.webp"), lossless=True, quality=100, method=6)
    pic.save(os.path.join(HERE, "lossless_q0.webp"), lossless=True, quality=0, method=0)
    pal = pic.quantize(colors=4).convert("RGB")
    pal.save(os.path.join(HERE, "lossless_palette.webp"), lossless=True)
    pic.quantize(colors=30).convert("RGB").save(os.path.join(HERE, "lossless_palette30.webp"), lossless=True)
    with_alpha(pic, "ramp").save(os.path.join(HERE, "lossless_exact.webp"), lossless=True, exact=True)
    picture(seed=9, w=300, h=40).save(os.path.join(HERE, "lossless_wide.webp"), lossless=True, method=6)
    # Animations with alpha: lossy, lossless, and mixed frames.
    frames = animation()
    frames[0].save(os.path.join(HERE, "anim_lossy.webp"), save_all=True, append_images=frames[1:], duration=[100, 50, 80, 120, 30], loop=0, quality=70)
    frames[0].save(os.path.join(HERE, "anim_lossless.webp"), save_all=True, append_images=frames[1:], duration=70, loop=3, lossless=True)
    frames[0].save(os.path.join(HERE, "anim_mixed.webp"), save_all=True, append_images=frames[1:], duration=60, loop=1, allow_mixed=True, quality=60, minimize_size=True)
    # An animation put together here, for what neither encoder writes: frames cleared to the
    # background when done, blended over a cleared frame, and over one that blends.
    built_animation()
    for f in sorted(os.listdir(HERE)):
        if f.endswith(".webp"):
            reference(f[:-5])


if __name__ == "__main__":
    main()
