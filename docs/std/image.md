# `image`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import image` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

Images as RGBA pixels, the PNG and GIF formats and decoders of JPEG, WebP, ICO and BMP files,
written in Uni ([`compiler/std/image.uni`](../../compiler/std/image.uni),
[`jpeg.uni`](../../compiler/std/image/jpeg.uni), [`gif.uni`](../../compiler/std/image/gif.uni),
[`webp.uni`](../../compiler/std/image/webp.uni) and [`ico.uni`](../../compiler/std/image/ico.uni)
beside it) with zlib, through
[`compress`](compress.md), for PNG's compression. It is what the `ui` module's pixel tests read
and write ([the proposal](../proposals/ui.md), sections 3.9 and 7.1, milestone U2): a renderer
reads its frame back into an `Image`, `encode_png` writes it, and `check_golden` compares it
with the expected image kept beside the test; and it is how [`ui`](ui.md) reads the pictures it
shows, PNG, JPEG, GIF, WebP, ICO or BMP. The [`vector`](vector.md) module rasterises paths into images.

```uni
@experimental import image
import fs

fn main(): Result<void> {
    var img = image.new(64, 32, image.Color { r: 245, g: 245, b: 247 })
    for x in 8..56 {
        img.set_pixel(x, 16, image.Color { r: 54, g: 111, b: 251 })
    }
    fs.write_bytes("line.png", image.encode_png(img))?
    const back = image.decode_png(fs.read_bytes("line.png")?)?
    print("{back.width}x{back.height} {back.pixel(10, 16)}")   // 64x32 Color { r: 54, g: 111, b: 251, a: 255 }
    print(image.compare(img, back).is_match())                  // true
}
```

## Images

An `Image` is `width` by `height` pixels, each four bytes of `pixels`: red, green, blue and
alpha, 8 bits each, **not premultiplied**, in rows from the top. It is a plain struct, so `==`
compares two images and `copy()` copies one.

| | |
|---|---|
| `image.new(width, height, color:)` | An image of one colour, transparent unless `color` is given |
| `img.pixel(x, y): Color`, `img.set_pixel(x, y, c)` | One pixel; outside the image stops the program |
| `img.fill(c)` | Every pixel |
| `img.blend(x, y, c, coverage)` | Draws `c` over a pixel with a coverage from 0 to 1, source over; outside the image does nothing |
| `image.Color { r, g, b, a }` | 8-bit channels, `a` 255 unless given |

## PNG

| Function | |
|---|---|
| `image.encode_png(img, color:, level:): List<u8>` | The image as a PNG |
| `image.decode_png(data, max_pixels:): Result<Image>` | The image in a PNG |
| `image.png_info(data): Result<PngInfo>` | What its header says: `width`, `height`, `bit_depth`, `color_type` (0, 2, 3, 4 or 6, as the format numbers them) and `interlaced` |

**Encoding** writes 8-bit samples in the colour type `color` asks for: `Rgba`, `Rgb`, `Gray`
or `GrayAlpha`, or `Auto` (the default), the smallest that keeps every pixel: grayscale when
red, green and blue are equal everywhere, without alpha when every pixel is opaque. `Gray` and
`GrayAlpha` keep the luma (Rec. 601) of colour pixels; `Rgb` and `Gray` drop alpha. Each row
gets the filter whose bytes, read as signed, add up to the least (libpng's heuristic), and the
rows are compressed at zlib's `level`, 0 to 9 (6 unless given). The chunks are `IHDR`, one
`IDAT` and `IEND`. Without zlib on the system, the rows are stored in uncompressed deflate
blocks, which is still a valid PNG, so encoding cannot fail. An image with no pixels, which
PNG cannot hold, or with a `pixels` list of the wrong length, stops the program.

**Decoding** reads every PNG of the specification into RGBA:

- colour types 0 (grayscale, 1, 2, 4, 8 or 16 bits), 2 (truecolour, 8 or 16), 3 (palette, 1, 2,
  4 or 8), 4 (grayscale and alpha, 8 or 16) and 6 (truecolour and alpha, 8 or 16);
- samples below 8 bits scaled to 8 (a 2-bit 1 is 85), 16-bit samples by their high byte;
- `tRNS`: a palette's alphas, or the gray or RGB value that is transparent (compared at the
  image's own depth);
- Adam7 interlacing, and image data split over many `IDAT` chunks;
- all five filters.

Gamma, colour spaces and the other ancillary chunks are read past, not applied, as most
decoders do by default. An index past the end of the palette is opaque black. A file whose
image data is whole but that ends without `IEND` decodes; anything after `IEND` is ignored.

### Untrusted input

`decode_png` is meant for files from anywhere. It fails, never stops the program, for data
that is not a valid PNG, and says where:

- a wrong signature, a chunk cut short, a chunk length over 2^31 - 1, a chunk type that is not
  four letters, or a CRC that does not match, in any chunk;
- an `IHDR` that is not first, comes twice, or holds a size of 0 or over 2^31 - 1, a colour
  type or bit depth that do not go together, or a compression, filter or interlace method
  that does not exist; an unknown critical chunk;
- a palette image without a palette, a palette that is not 1 to 256 colours, no image data,
  image data that does not inflate, or inflates to less than the image needs, or a row with a
  filter type over 4.

**Limits.** An image of more than `max_pixels` pixels (`image.MAX_PIXELS`, 16 Mi, as 4096 by
4096, unless given; 0 for none) is refused from its header, before anything is decompressed.
The image data is read where it is in the file, inflated a couple of kilobytes of it at a time
with a limit of the size the header implies (plus 1 KB), so a few bytes made to inflate to
gigabytes stop there, and the rows that are whole are unfiltered and turned into pixels as
they come; only the last of them and a part of the next are kept. So the memory decoding takes,
beside the file itself, is the image's own: 4 bytes a pixel, 64 MiB at the default limit, plus
a few megabytes at most for the piece being inflated and the rows kept. The pixels are allocated
once the first row is whole, zeroed, so a file that claims a large image but holds no whole row
takes little.

```
invalid PNG at byte 29: the CRC of chunk IHDR is wrong
invalid PNG at byte 24: colour type 2 cannot have bit depth 3
invalid PNG at byte 16: the image is 40000 by 40000 pixels, more than the limit of 16777216
invalid PNG: the image data is 4001 bytes, not 16004000
invalid PNG: row 0 has filter type 5, which does not exist
```

## JPEG

| Function | |
|---|---|
| `image.decode_jpeg(data, max_pixels:, upright:): Result<Image>` | The image in a JPEG, opaque RGBA, turned upright as its EXIF orientation says unless `upright: false` |
| `image.jpeg_info(data): Result<JpegInfo>` | What its header says: `width` and `height` as stored, `components` (1 grayscale, 3 colour, 4 CMYK), `progressive`, and the EXIF `orientation`, 1 to 8 (1 when there is none) |
| `image.decode(data, max_pixels:): Result<Image>` | The image in a PNG, JPEG, GIF, WebP, ICO or BMP file, told apart by their first bytes; a JPEG is turned upright, a GIF or an animated WebP gives its first frame and an icon its largest image |

```uni
@experimental import image
import fs

fn main(): Result<void> {
    const photo = image.decode(fs.read_bytes("photo.jpg")?)?
    print("{photo.width}x{photo.height}")     // as it should stand: 3024x4032 for a portrait photo
}
```

**Decoding** reads the JPEG files cameras, phones and editors write:

- baseline and extended sequential DCT (SOF0, SOF1) and progressive DCT (SOF2), with spectral
  selection and successive approximation, Huffman coded;
- 8-bit samples, grayscale (one component) or colour (three): YCbCr, or RGB where an Adobe
  marker says so (transform 0) or, without JFIF and Adobe markers, the components are named
  `R`, `G`, `B`, as libjpeg decides;
- any sampling factors from 1 to 4: 4:4:4, 4:2:2, 4:2:0, 4:4:0, 4:1:1 and the rest;
- restart intervals (DRI and RST0 to RST7), and scans of one component or several, in any
  number (up to 1000);
- the EXIF orientation (APP1, either byte order): with `upright` (the default) the pixels are
  turned and mirrored so that a photo taken with the phone turned stands as it was taken, and
  `width` and `height` are swapped for orientations 5 to 8. `upright: false` gives the pixels as stored, and `jpeg_info` says the
  orientation.

The pixels are libjpeg's: the inverse DCT is its integer one (`jidctint.c`, the default of
libjpeg and libjpeg-turbo), chroma is upsampled as its default "fancy" upsampling does
(triangle filters for 2:1 across, down or both, on components more than 2 samples wide across;
each sample repeated otherwise), and YCbCr becomes RGB with its fixed-point factors. Every file
of the tests decodes to exactly what Pillow, on libjpeg-turbo, gives. Colour profiles (ICC in
APP2) are read past, not applied, as for PNG; so are comments, thumbnails and the other
markers.

**Not decoded**, with an error that says so (`cannot decode the JPEG: ...`): CMYK and YCCK
(four components), two components, arithmetic coding (SOF9 to SOF15), 12-bit samples,
lossless (SOF3) and hierarchical files, and a height given only after the first scan (DNL).

### Untrusted input

`decode_jpeg` fails, never stops the program, for data that is not a valid JPEG, and says where
(`invalid JPEG at byte N: ...`):

- no SOI marker at the start; a segment cut short or shorter than its length field; a second
  SOI or frame header; a scan before the frame header, or none at all;
- a frame of 0 columns, samples of another precision, sampling factors outside 1 to 4, two
  components with one number; a quantization or Huffman table of a class, number or precision
  that does not exist, or a Huffman table with more codes of a length than there can be;
- a scan that names a component the frame does not have, uses a table that is not defined, or
  has a spectral selection or successive approximation its kind of frame cannot have;
- entropy-coded data with a Huffman code its table does not have, a run past the end of a block,
  or no restart marker where the interval puts one;
- data cut short: as soon as a scan uses a bit past the end of its data, before the marker that
  ends it or the end of the file, it fails (`progressive scan 5 is cut short: the file ends in
  it`), and so does a progressive file that ends between its scans. A sequential file whose
  scans are whole but that ends without its EOI marker decodes, as libjpeg decodes it.

Bytes between segments that are not a marker are skipped, as libjpeg skips them. An EXIF block
that cannot be read, or an orientation that is not 1 to 8, is passed over.

**Limits.** An image of more than `max_pixels` pixels (`image.MAX_PIXELS`, 16 Mi, unless given;
0 for none) is refused from its frame header: a 12-megapixel photo is under it, a
48-megapixel one needs `max_pixels` given. A component's samples are allocated, zeroed, at
the first scan that has data for it, so a file that claims a large image but holds little data
takes little memory before it fails. A whole decode takes the image's 4 bytes a pixel, plus its
samples (1.5 bytes a pixel for 4:2:0, 3 for 4:4:4) and, for a progressive file, 2 bytes for each
sample's coefficient until the last scan; the file itself is read where it is.

```
invalid JPEG at byte 89: the DQT segment is cut short: it is 67 bytes, and 9 are left
invalid JPEG at byte 730: scan 1 is cut short: the file ends in it
invalid JPEG at byte 921: scan 1 has no restart marker after its MCU 3
invalid JPEG at byte 163: the image is 45 by 37 pixels, more than the limit of 1000
cannot decode the JPEG: CMYK and other images of 4 components are not supported
```

## GIF, ICO and BMP

| Function | |
|---|---|
| `image.decode_gif(data, max_pixels:): Result<Image>` | The first frame of a GIF |
| `image.decode_gif_frames(data, max_pixels:, max_frames:): Result<Animation>` | Every frame, each drawn over the frames before it as the file says: `width`, `height`, `frames` (each a `Frame` of `image`, the whole canvas, and `delay_ms`) and `loops` (0 forever, 1 once). At most `max_frames`, 1000 unless given |
| `image.encode_gif(frames, loops:): List<u8>` | A GIF of `frames`, all one size, looping forever unless `loops:` says |
| `image.ico_entries(data): Result<List<IconEntry>>` | The images of a Windows icon: `width`, `height`, `bits` and whether it is a `png` |
| `image.decode_ico(data, size:, max_pixels:): Result<Image>` | The smallest image of an icon at least `size` wide, or the largest when none is (the largest unless `size:` is given) |
| `image.decode_bmp(data, max_pixels:): Result<Image>` | The image in a BMP file |

```uni
@experimental import image
import fs

fn main(): Result<void> {
    const spinner = image.decode_gif_frames(fs.read_bytes("spinner.gif")?)?
    for f in spinner.frames {
        print("{f.image.width}x{f.image.height} for {f.delay_ms} ms")
    }
    const favicon = image.decode_ico(fs.read_bytes("favicon.ico")?, size: 32)?
    print("{favicon.width}x{favicon.height}")    // 32x32, or the largest if none is that wide
    fs.write_bytes("again.gif", image.encode_gif(spinner.frames))?
}
```

**GIF** decoding reads GIF87a and GIF89a: global and local palettes, transparency, interlacing,
each disposal method (leave, clear to the background, restore the frame before) and the
NETSCAPE loop count. A frame's delay is kept as the file gives it, in milliseconds. Encoding
writes each frame whole with its own palette: an image of at most 255 colours keeps them
exactly, and one of more is reduced to 255 by median cut and the nearest colour, without
dithering; alpha below 128 is transparent.

**ICO** reads the icon's directory and decodes the image chosen, PNG or bitmap; **BMP** reads
bitmaps of 1, 4, 8, 16, 24 and 32 bits, with bit fields, from the bottom up or the top down,
and an icon's mask. A 32-bit bitmap whose alpha is all 0 is opaque, as Windows draws it. Not
decoded, with an error that says so: run-length (RLE) and embedded JPEG or PNG bitmaps.

All three fail, never stop the program, for data that is not valid, and say where:

```text
invalid GIF at byte 6: the image is 23 by 17 pixels, more than the limit of 100
invalid BMP at byte 14: the bitmap's header is cut short
```

## WebP

| Function | |
|---|---|
| `image.webp_info(data): Result<WebpInfo>` | What the header says, without decoding: `width`, `height`, `has_alpha`, `lossless`, `animated`, `frames` and `loops` |
| `image.decode_webp(data, max_pixels:): Result<Image>` | The image, or the first frame of an animation as it shows |
| `image.decode_webp_frames(data, max_pixels:, max_frames:): Result<Animation>` | Every frame, each the whole canvas as it shows then, with its duration as `delay_ms`, and `loops`. At most `max_frames`, 1000 unless given (0 for no limit) |

```uni
@experimental import image
import fs

fn main(): Result<void> {
    const data = fs.read_bytes("sticker.webp")?
    const info = image.webp_info(data)?
    print("{info.width}x{info.height}, {info.frames} frames")
    const sticker = image.decode_webp_frames(data)?
    fs.write_bytes("first.png", image.encode_png(sticker.frames[0].image))?
}
```

The decoder reads lossy images (VP8 key frames, with any number of partitions, segments and
both loop filters), with or without an alpha channel, raw or compressed and with each of its
filters; lossless images (VP8L) with every transform, the colour cache and Huffman groups; and
animations, each frame drawn as libwebp's animation decoder draws it: on a canvas that starts
transparent, a frame that blends drawn over what is there, and one that says so cleared to
transparent before the next. The arithmetic is libwebp's own, its loop filters, its "fancy"
upsampling of the chroma and its conversion to RGB, so a file decodes to exactly the pixels
libwebp gives, and the browsers and image programs built on it. Pixels are not premultiplied.
The ICC profile, EXIF and XMP chunks are read past, not applied. Like the others it fails, never
stops the program, for data that is not valid, and says where:

```text
invalid WebP at byte 0: the image is 200 by 150 pixels, more than the limit of 1000
invalid WebP at byte 814: a lossy image's last partition is empty
```

## Comparing images

| Function | |
|---|---|
| `image.compare(a, b, tolerance:): Comparison` | How two images differ: `same_size`, `differing` (pixels with a channel that differs by more than `tolerance`), `largest` (the largest channel difference, 0 to 255) and `x`, `y` (the first pixel that differs, -1, -1 if none); `c.is_match(max_differing:)` asks whether they are the same size and at most that many pixels differ |
| `image.diff(a, b, tolerance:): Image` | Where they differ: differing pixels in red, brighter the more they differ, over a faded grey copy of `a`; where only one of two images of different sizes has a pixel, magenta |
| `image.check_golden(img, path, tolerance:, max_differing:): Result<void>` | Compares `img` with the PNG at `path`, the expected image of a pixel test |

`check_golden` fails unless the images are the same size and at most `max_differing` pixels
differ by more than `tolerance` in a channel, and then writes what was drawn beside the golden
as `NAME.actual.png` and the difference as `NAME.diff.png`, naming both in its error with how
many pixels differ, by how much and where the first is. With the environment variable
`UNI_UPDATE_GOLDEN=1` it writes `img` to `path` instead, and passes: that is how goldens are
made and updated. It is `@blocking`, as it reads and writes files. `ui.gpu`'s `expect_png` is
this, for an image a GPU drew, stopping the test when it fails.

```uni
@experimental import image

test "the chart draws as before" {
    const img = draw_chart()
    image.check_golden(img, "golden/chart.png", tolerance: 1)?
}
```

## Tests

- **PngSuite.** [`compiler/tests/image.rs`](../../compiler/tests/image.rs) decodes every image
  of PngSuite, Willem van Schaik's PNG conformance images: all 161 valid ones give exactly the
  pixels the Rust `png` crate gives (CRC-32 of the RGBA, in
  [`compiler/tests/image/pngsuite.txt`](../../compiler/tests/image/pngsuite.txt)), encode again
  and decode back to the same pixels, and the 14 broken ones are refused. The images are fetched
  by `compiler/tests/image/fetch_pngsuite.sh` from a pinned commit, with a checksum; without
  them the test passes, saying so.
- **Round trips and malformed input.**
  [`std_image_png.uni`](../../compiler/tests/programs/std_image_png.uni) encodes in each colour
  type and at each level and decodes back; and refuses every truncation of a file, every bit
  flipped in its header, and chunks damaged with their CRCs fixed up so the decoder reads on.
- **JPEG against libjpeg.** [`std_image_jpeg.uni`](../../compiler/tests/programs/std_image_jpeg.uni)
  decodes the files of [`compiler/tests/jpeg`](../../compiler/tests/jpeg), which
  [`make.py`](../../compiler/tests/jpeg/make.py) writes with Pillow and ImageMagick (baseline
  4:2:0, 4:2:2, 4:4:0, 4:1:1 and 4:4:4, grayscale, progressive colour and grayscale, restart
  intervals in sequential and progressive files, Adobe RGB, an EXIF-rotated photo), and checks
  each against the PNG beside it, the same file decoded by Pillow on libjpeg-turbo: the largest
  difference of a channel must be at most 2, and the mean at most 0.25 (they are all 0). It
  turns an image in each of the eight EXIF orientations, in either byte order, and refuses every
  truncation of a file, CMYK, arithmetic coding, 12-bit samples, lossless and hierarchical
  frames, a restart marker that is missing and a Huffman code that does not exist; every bit
  flipped in a file gives an image or an error, never a stop. While it was written the decoder
  also matched Pillow exactly on 132 more files: sizes from 1 by 1 to 100 by 3, each sampling,
  baseline and progressive.
- **GIF, ICO and BMP against Pillow.** [`std_image_gif.uni`](../../compiler/tests/programs/std_image_gif.uni)
  decodes the files of [`compiler/tests/gif`](../../compiler/tests/gif), which
  [`make.py`](../../compiler/tests/gif/make.py) writes with Pillow (a still, an interlaced and a
  transparent GIF, an animation with each disposal method, icons of PNG images and of 32-bit
  bitmaps, and BMP files of 24, 8 and 1 bits), and each gives exactly the pixels Pillow gives.
  GIFs it writes decode back to the same frames, exactly with few colours; and every
  truncation and every byte changed in a file gives an image or an error, never a stop.
- **WebP against libwebp.** [`std_image_webp.uni`](../../compiler/tests/programs/std_image_webp.uni)
  decodes the files of [`compiler/tests/webp`](../../compiler/tests/webp), which
  [`make.py`](../../compiler/tests/webp/make.py) writes with Pillow and ImageMagick, both on
  libwebp (lossy images at low and high quality, from 1 by 1 to 200 by 150, with the simple, the
  normal and no loop filter; lossy with alpha, raw and with each alpha filter; lossless with
  and without a palette, at the lowest and highest effort; and animations of lossy, lossless and
  mixed frames, one put together by hand with frames that clear their place and blend over a
  cleared one, which neither encoder writes), and each gives exactly the pixels Pillow gives on
  libwebp 1.6. Every truncation tried and every byte changed in the headers, and one in seven
  past them, gives an image or an error, never a stop. While it was written the decoder also
  matched libwebp exactly on the 12-megapixel files of the benchmark. No encoder at hand writes
  a lossy image of more than one partition, so those are read as the format says but not tested
  against a file.
- **Fuzzing.** `image` is a target of `uni-fuzz parsers`
  ([`compiler/fuzz/targets/image.uni`](../../compiler/fuzz/targets/image.uni)), seeded with
  PngSuite images: it decodes any bytes, with CRCs fixed up or not and with small pixel limits,
  and checks that what decodes encodes back to itself. JPEG is the target
  [`jpeg.uni`](../../compiler/fuzz/targets/jpeg.uni), seeded with the files of the tests: it
  decodes any bytes, upright or not, with small pixel limits, and checks that what decodes
  agrees with `jpeg_info` and `image.decode`. WebP is the target [`webp.uni`](../../compiler/fuzz/targets/webp.uni),
  seeded the same way: it decodes any bytes, the first frame or every frame, with small pixel
  limits, and checks that what decodes agrees with `webp_info`, `decode_webp` and
  `image.decode`. Run for five minutes while it was written, 105,000 inputs, it found nothing.

## Performance

[`bench/image/image.uni`](../../bench/image/image.uni) on a 1024 by 1024 RGBA image (4 MB of
pixels), on one core of a shared 2.1 GHz Xeon, release build, the spread of three runs, in
megabytes of RGBA a second:

| | Encode | Decode |
|---|---|---|
| Interface-like (flat colours, gradients, antialiased edges): 18 KB of PNG | 54 to 76 MB/s | 250 to 375 MB/s |
| Noise: 4.2 MB of PNG | 18 to 25 MB/s | 120 to 155 MB/s |
| Filters alone (level 0) | 67 to 71 MB/s | |

Encoding is mostly the filter choice, which tries all five filters on every row; decoding is
mostly zlib. A frame of 800 by 600 encodes in about 30 ms.

[`bench/image/jpeg.uni`](../../bench/image/jpeg.uni) decodes JPEG files of 4032 by 3024 pixels
(12.2 megapixels, a phone camera's size, written by
[`bench/image/make_photos.py`](../../bench/image/make_photos.py)), on the same machine, the
fastest of five decodes, the spread of three runs; Pillow 13 on libjpeg-turbo, with its SIMD,
for comparison:

| | Decode | Pillow |
|---|---|---|
| Baseline 4:2:0, quality 90: 2.6 MB | 116 to 122 ms (100 to 105 MP/s) | 79 ms |
| Progressive 4:2:0, quality 90: 2.3 MB | 234 to 246 ms (50 to 52 MP/s) | 150 ms |
| Baseline 4:4:4, quality 95: 9.1 MB | 210 to 212 ms (58 MP/s) | 141 ms |

Most of the time is the Huffman decoding, a table look-up of 9 bits for each code and, for the
common short AC values, the value with it; then the inverse DCT and the colour conversion. A
progressive file keeps every coefficient until its last scan and goes over the blocks once a
scan, which doubles the time.

[`bench/image/webp.uni`](../../bench/image/webp.uni) decodes the same picture saved as WebP by
`make_photos.py`, measured the same way; Pillow on libwebp 1.6, for comparison:

| | Decode | Pillow |
|---|---|---|
| Lossy, quality 85: 1.7 MB | 543 to 577 ms (21 to 22 MP/s) | 281 ms |
| Lossless: 21.6 MB | 620 to 630 ms (19 to 20 MP/s) | 395 ms |

## Not yet

Writing other bit depths, palettes or interlaced files; applying gamma and colour profiles;
APNG; encoding JPEG and WebP, and decoding CMYK, arithmetic-coded and 12-bit JPEG; other
formats (HEIC, AVIF).
