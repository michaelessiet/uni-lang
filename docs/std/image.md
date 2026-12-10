# `image`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import image` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

Images as RGBA pixels and the PNG format, written in Uni
([`compiler/std/image.uni`](../../compiler/std/image.uni)) with zlib, through
[`compress`](compress.md), for the compression. It is what the `ui` module's pixel tests read
and write ([the proposal](../proposals/ui.md), sections 3.9 and 7.1, milestone U2): a renderer
reads its frame back into an `Image`, `encode_png` writes it, and `check_golden` compares it
with the expected image kept beside the test. The [`vector`](vector.md) module rasterises paths
into images.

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
gigabytes stop there, and each row is unfiltered and turned into pixels as it comes; only the
row before it is kept. So the memory decoding takes, beside the file itself, is the image's own:
4 bytes a pixel, 64 MiB at the default limit, plus two rows and a few megabytes at most for a
piece being inflated. An image that is not interlaced grows a row at a time, so a file that
claims a large image but holds little data stops having used little; an interlaced one takes
the whole image's memory once its first row is read.

```
invalid PNG at byte 29: the CRC of chunk IHDR is wrong
invalid PNG at byte 24: colour type 2 cannot have bit depth 3
invalid PNG at byte 16: the image is 40000 by 40000 pixels, more than the limit of 16777216
invalid PNG: the image data is 4001 bytes, not 16004000
invalid PNG: row 0 has filter type 5, which does not exist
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
- **Fuzzing.** `image` is a target of `uni-fuzz parsers`
  ([`compiler/fuzz/targets/image.uni`](../../compiler/fuzz/targets/image.uni)), seeded with
  PngSuite images: it decodes any bytes, with CRCs fixed up or not and with small pixel limits,
  and checks that what decodes encodes back to itself.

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

## Not yet

Writing other bit depths, palettes or interlaced files; applying gamma and colour profiles;
APNG; other formats (JPEG, WebP, GIF), which the proposal binds from C at milestone U4.
