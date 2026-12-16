"""Writes the GIF, ICO and BMP files std_image_gif.uni decodes, and what Pillow decodes each to.

Each NAME.gif, NAME.ico or NAME.bmp is a small picture saved by Pillow; NAME.png beside it is
that file decoded by Pillow, as RGBA (for an animation, NAME.N.png is frame N as it shows then,
the frames before it drawn and disposed of). The decoder must give those pixels exactly. Run it
from anywhere; it needs Pillow:

    python3 -I compiler/tests/gif/make.py
"""

import os

from PIL import Image, ImageSequence

HERE = os.path.dirname(os.path.abspath(__file__))
W, H = 23, 17


def picture(seed=0):
    img = Image.new("RGB", (W, H))
    px = img.load()
    for y in range(H):
        for x in range(W):
            px[x, y] = ((x * 11 + seed * 40) % 256, (y * 15 + seed * 20) % 256, ((x + y) * 7) % 256)
    return img


def rgba_png(img, name):
    img.convert("RGBA").save(os.path.join(HERE, name))


def write_gif(name, **options):
    path = os.path.join(HERE, name + ".gif")
    options["image"].save(path, **{k: v for k, v in options.items() if k != "image"})
    return path


def main():
    # A still image of a few colours, and the same interlaced.
    still = picture().quantize(colors=16)
    for name, interlace in (("still", False), ("interlaced", True)):
        path = os.path.join(HERE, name + ".gif")
        still.save(path, interlace=interlace)
        rgba_png(Image.open(path), name + ".png")

    # Transparency: index 0 is transparent.
    clear = picture(1).quantize(colors=8)
    path = os.path.join(HERE, "transparent.gif")
    clear.save(path, transparency=0)
    rgba_png(Image.open(path), "transparent.png")

    # An animation of three frames, each smaller than the canvas after the first, with each
    # disposal method, played without end.
    frames = []
    for i in range(3):
        f = Image.new("RGBA", (W, H), (0, 0, 0, 0))
        inner = picture(i + 2).crop((0, 0, W - 4 * i, H - 3 * i))
        f.paste(inner, (2 * i, i))
        frames.append(f)
    path = os.path.join(HERE, "animated.gif")
    frames[0].save(path, save_all=True, append_images=frames[1:], duration=[100, 250, 70], loop=0, disposal=[1, 2, 3], optimize=False)
    for n, frame in enumerate(ImageSequence.Iterator(Image.open(path))):
        rgba_png(frame, "animated.{}.png".format(n))

    # An icon with PNG images, and one with bitmaps (32 bits with alpha).
    icon = picture(3).convert("RGBA")
    ipx = icon.load()
    for y in range(H):
        for x in range(W):
            if (x + y) % 5 == 0:
                ipx[x, y] = (ipx[x, y][0], ipx[x, y][1], ipx[x, y][2], 0)
    big = icon.resize((32, 32), Image.NEAREST)
    big.save(os.path.join(HERE, "png.ico"), sizes=[(16, 16), (32, 32)])
    big.save(os.path.join(HERE, "bitmap.ico"), sizes=[(16, 16), (32, 32)], bitmap_format="bmp")
    for name in ("png", "bitmap"):
        rgba_png(Image.open(os.path.join(HERE, name + ".ico")), name + ".ico.png")

    # BMP files: 24 bits, 8 bits of palette and 1 bit. (Pillow reads a 32-bit one without its
    # alpha, where browsers use it; the 32-bit bitmaps of bitmap.ico stand for it.)
    rgb = picture(4)
    rgb.save(os.path.join(HERE, "rgb24.bmp"))
    rgb.quantize(colors=200).save(os.path.join(HERE, "palette8.bmp"))
    rgb.convert("1").save(os.path.join(HERE, "mono1.bmp"))
    for name in ("rgb24", "palette8", "mono1"):
        rgba_png(Image.open(os.path.join(HERE, name + ".bmp")), name + ".bmp.png")


main()
