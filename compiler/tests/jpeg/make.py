"""Writes the JPEG files std_image_jpeg.uni decodes, and what libjpeg decodes each to.

Each NAME.jpg is a small picture (gradients, hard edges, saturated colours and noise, at a size
that is not a whole number of blocks) saved by Pillow, or by ImageMagick for the sampling
factors Pillow does not write; NAME.png beside it is the same file decoded by Pillow, which
uses libjpeg-turbo (as RGB, or as grayscale for a grayscale file). The decoder must give those
pixels within a small tolerance. Run it from anywhere; it needs Pillow and ImageMagick's
`convert`:

    python3 -I compiler/tests/jpeg/make.py
"""

import io
import os
import random
import subprocess

from PIL import Image, ImageOps

HERE = os.path.dirname(os.path.abspath(__file__))
W, H = 45, 37


def picture():
    rng = random.Random(7)
    img = Image.new("RGB", (W, H))
    px = img.load()
    for y in range(H):
        for x in range(W):
            r = x * 255 // (W - 1)
            g = y * 255 // (H - 1)
            b = (x * 7 + y * 13) % 256
            if 10 <= x < 22 and 8 <= y < 20:
                r, g, b = 255, 0, 40
            if (x - 32) ** 2 + (y - 26) ** 2 < 60:
                r, g, b = 20, 230, 255
            n = rng.randint(-12, 12)
            px[x, y] = tuple(max(0, min(255, c + n)) for c in (r, g, b))
    return img


def save(name, img, **options):
    img.save(os.path.join(HERE, name + ".jpg"), **options)


def magick(name, src, *args):
    """`convert` writes the file, for sampling factors Pillow cannot ask for."""
    path = os.path.join(HERE, name + ".jpg")
    tmp = os.path.join(HERE, name + ".ppm")
    src.save(tmp)
    try:
        subprocess.run(["convert", tmp, "-strip", "-quality", "85", *args, path], check=True)
    finally:
        os.remove(tmp)


def reference(name):
    with Image.open(os.path.join(HERE, name + ".jpg")) as im:
        im.load()
        out = im if im.mode in ("L", "RGB") else im.convert("RGB")
        out.save(os.path.join(HERE, name + ".png"), optimize=True)


def exif(orientation):
    e = Image.Exif()
    e[0x0112] = orientation
    return e.tobytes()


def main():
    src = picture()
    save("baseline_420", src, quality=85, subsampling="4:2:0")
    save("baseline_422", src, quality=85, subsampling="4:2:2")
    save("baseline_444", src, quality=85, subsampling="4:4:4")
    magick("baseline_440", src, "-sampling-factor", "1x2")
    magick("baseline_411", src, "-sampling-factor", "4x1")
    save("gray", src.convert("L"), quality=85)
    save("progressive_420", src, quality=85, subsampling="4:2:0", progressive=True)
    save("progressive_gray", src.convert("L"), quality=85, progressive=True)
    save("restart_420", src, quality=85, subsampling="4:2:0", restart_marker_blocks=3)
    save("restart_progressive", src, quality=85, subsampling="4:2:0", progressive=True, restart_marker_rows=1)
    save("adobe_rgb", src, quality=85, subsampling="4:4:4", keep_rgb=True)
    save("exif_6", src, quality=85, subsampling="4:2:0", exif=exif(6))
    save("cmyk", src.convert("CMYK"), quality=85)
    for name in sorted(f[:-4] for f in os.listdir(HERE) if f.endswith(".jpg")):
        if name != "cmyk":
            reference(name)
    # The EXIF one as it should stand.
    with Image.open(os.path.join(HERE, "exif_6.jpg")) as im:
        ImageOps.exif_transpose(im).save(os.path.join(HERE, "exif_6.upright.png"), optimize=True)


if __name__ == "__main__":
    main()
