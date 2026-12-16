"""Writes the 12-megapixel files bench/image/jpeg.uni and webp.uni were measured on, into the
folder given (default: the current one): a picture of 4032 by 3024 pixels, a phone camera's
size, made of smooth shapes and fine noise, saved by Pillow as JPEG at quality 90 with 4:2:0
chroma, baseline and progressive, and at quality 95 with 4:4:4 chroma, and as WebP, lossy at
quality 85 and lossless. Needs Pillow and NumPy.

    python3 -I bench/image/make_photos.py /tmp/photos
"""

import os
import sys

import numpy as np
from PIL import Image

W, H = 4032, 3024


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else "."
    os.makedirs(out, exist_ok=True)
    y, x = np.mgrid[0:H, 0:W].astype(np.float32)
    rng = np.random.default_rng(1)
    r = 120 + 90 * np.sin(x / 210.0) * np.cos(y / 330.0) + rng.normal(0, 6, (H, W))
    g = 130 + 70 * np.sin((x + y) / 470.0) + 30 * np.sin(x / 23.0) * np.sin(y / 29.0) + rng.normal(0, 6, (H, W))
    b = 110 + 80 * np.cos(np.hypot(x - 2000, y - 1500) / 160.0) + rng.normal(0, 6, (H, W))
    img = Image.fromarray(np.clip(np.stack([r, g, b], -1), 0, 255).astype(np.uint8))
    img.save(os.path.join(out, "photo_420.jpg"), quality=90, subsampling="4:2:0")
    img.save(os.path.join(out, "photo_420_progressive.jpg"), quality=90, subsampling="4:2:0", progressive=True)
    img.save(os.path.join(out, "photo_444.jpg"), quality=95, subsampling="4:4:4")
    img.save(os.path.join(out, "photo_lossy.webp"), quality=85)
    img.save(os.path.join(out, "photo_lossless.webp"), lossless=True)


if __name__ == "__main__":
    main()
