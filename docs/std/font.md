# `font`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import font` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

Fonts: loading them from files and memory, shaping text with
[HarfBuzz](https://harfbuzz.github.io), rendering glyphs with [FreeType](https://freetype.org),
and packing the rendered glyphs into atlases for a renderer. It is the bottom of the `ui`
module's text ([the proposal](../proposals/ui.md), section 3.3), and usable on its own. The
module is Uni ([`compiler/std/font.uni`](../../compiler/std/font.uni)) over a small C file
([`compiler/std/native/font.c`](../../compiler/std/native/font.c)) and the two libraries, which
are compiled from the sources vendored in [`compiler/third_party`](../../compiler/third_party)
the first time a program that imports `font` is built with a compiler and its flags (about 10
seconds on four cores, then cached), so nothing needs to be installed, on any target.

```uni
@experimental import font

fn main(): Result<void> {
    const f = font.load("fonts/NotoSans-Regular.ttf")?
    print("{f.family} {f.style}: {f.metrics.units_per_em} units per em")
    const run = f.shape("office", 16)
    for g in run.glyphs {
        print("glyph {g.id} from byte {g.cluster}, advance {g.x_advance:.2}")
    }
    const bitmap = f.render(run.glyphs[0].id, 32)?
    print("{bitmap.width}x{bitmap.height}")
    return
}
```

## Fonts

| | |
|---|---|
| `font.load(path, index: 0)` | Face `index` of a TrueType or OpenType file, or of a collection (`.ttc`, `.otc`); `@blocking` |
| `font.from_bytes(data, index: 0)` | The same from bytes in memory, which are copied |
| `font.map(path, index: 0, name: "", variations: [])` | Face `index` of a file, or the face whose PostScript name (or named instance's) is `name`, mapped rather than read: pages are read as shaping and rendering need them, so a system font of many megabytes costs little until used. `variations` (`font.Variation { tag: "wght", value: 700 }`) picks an instance of a variable font; axes not given keep their defaults, and values are clamped. The file must not change while the font is open |
| `font.load_all(path)` | Every face of a file, in order |
| `font.face_count(data)` | How many faces the bytes of a font file hold |

A `Font` has `id` (a number no other font of the program has, for cache keys), `family` and
`style` (the typographic names where the font has them), `index`, `metrics`, `has_color`, and
`weight` (100 to 900, 400 for regular) and `italic`, from the face's OS/2 table and style name,
by which [`text`](text.md) chooses a face from a family.
Copies (`f.copy()`) share the face, which is closed with the last of them. Errors name the file
and say whether it is not a font or has no such face.

| Method | Gives |
|---|---|
| `f.metrics` | `Metrics` in font units: `units_per_em`, `ascender`, `descender` (negative), `line_gap`, `cap_height`, `x_height`, `underline_position`, `underline_thickness`, `strikeout_position`, `strikeout_thickness`, `glyph_count` |
| `f.line_metrics(size)` | `LineMetrics` in pixels at a size: `ascent`, `descent` (both positive), `line_gap`, `line_height` |
| `f.glyph_for(c)`, `f.has_char(c)` | The glyph for a character, as `u32?`; whether there is one |
| `f.advance(glyph, size)` | How far a glyph moves the pen before shaping |
| `f.shape(text, size, run:)` | Shapes a run (below); also `font.shape(f, text, size, run:)` |
| `f.render(glyph, size, x:, y:, color:, skew:)` | Renders a glyph (below) |

## Shaping

A **run** is a piece of a paragraph in one script and one direction. `Run` names it: the bytes
`start` to `end` of the text (the rest is context, which shaping reads but does not shape, so a
run cut out of an Arabic word still joins and an Indic syllable at its edge still forms), the
ISO 15924 `script` (`Latn`, `Arab`; empty to take the script of its first letter), the
`direction` (`Auto`, `LeftToRight`, `RightToLeft`, `TopToBottom`, `BottomToTop`), a BCP 47
`language` (`ar`, `sr-Latn`; it chooses local forms) and `features`.

```uni
const word = arabic.shape(text, 20, run: font.Run { start: 11, end: 25, script: "Arab", direction: RightToLeft })
const plain = latin.shape("office", 16, run: font.Run { features: [font.Feature { tag: "liga", value: 0 }] })
const small = latin.shape("Uni", 16, run: font.Run { features: [font.parse_feature("smcp")?] })
```

A `Feature` is an OpenType tag with a `value` (1 on, 0 off, or an alternate's number) over the
bytes `start` to `end` (-1 for the end). `font.parse_feature(text)` reads HarfBuzz's and CSS's
form: `liga=0`, `-kern`, `+smcp`, `aalt=2`, `smcp[3:5]`.

The result, `Shaped`, has `glyphs` in visual order (left to right, so a right-to-left run's
clusters go down), their total `advance`, the `start` and `end` shaped, the `direction` and
`script` it was shaped as, the `font`'s `id` and the `size`. Each `Glyph` has its `id`, its
`cluster` (the byte offset in the whole text of the first character it comes from: a ligature
stands for several, and several glyphs may share one), `x_advance`, `y_advance`, `x_offset`
and `y_offset` in pixels (offsets and `y_advance` point up, as in fonts), and
`unsafe_to_break`: a line may be cut before a glyph, and the two halves reused without shaping
again, only where it is `false`. HarfBuzz positions come out in font units and are scaled, so a
run's glyphs and clusters do not depend on its size.

`font.guess(text, start:, end:)` gives the direction and script a run marked `Auto` is shaped
as. A run of digits and punctuation has no script (`""`).

### Fallback

`font.shape_fallback(fonts, text, size, run:)` shapes a run with a list of fonts: each
character goes to the first font that has it, combining marks, joiners, variation selectors,
emoji modifiers and spaces stay with the font before them when it has them, and a character no
font has goes to the font before it (or the first, which draws its missing glyph). Each stretch
with one font is shaped as a run of its own, with the whole text as context, and the stretches
come back in the order of the text. With `direction: Auto` each stretch takes its own script's
direction; a run from bidirectional analysis passes its direction. The table of characters that
stay with their base is rough; a line-layout layer that has grapheme clusters from `unicode`
passes runs that do not split them.

### The shaping cache

`ShapeCache` keeps shaped runs by font, size, run and the text in and close around it, so a
run stays shaped when the text far from it changes. `cache.shape(f, text, size, run:)`
gives a `shared Shaped`, shaped now or found; `cache.end_frame()` keeps what the frame did not
use one frame more and then forgets it, as GPUI's text system does, so steady frames shape
nothing and the cache holds only what is on screen. `hits`, `misses` and `len()` say how it
does. A run is looked up by a hash of its font, size, numbers and text, made without making
any text, and told from another that hashes alike by comparing what each was shaped from.

### With `unicode`

The [`unicode`](unicode.md) module finds the runs ("A line layout layer"): `script_runs(text)`
splits a paragraph by script, and `script.tag()` is the tag `Run.script` takes; the bidi levels
split those where the direction changes; each piece is then shaped with
`f.shape(paragraph, size, run: font.Run { start, end, script: tag, direction })`, or with
`shape_fallback` to split it by font as well. The line breaker adds up the advances between
break opportunities, and reshapes at a break only where the glyph after it is
`unsafe_to_break`. The [`text`](text.md) module is that layer: line layout, wrapping, rich
text, hit-testing and selections, on which `ui` sets its text.

## Rendering

`f.render(glyph, size, x: 0, y: 0, color: false, skew: 0)` renders a glyph at `size` device
pixels per em (logical size times the scale factor), moved right by `x` and up by `y` pixels,
unhinted and antialiased, its outline slanted right by `skew` pixels across for each pixel up
(`font.OBLIQUE`, about 12 degrees as FreeType slants, for italic in a face without one; bitmap
glyphs are not slanted). The `Bitmap` is `width` by `height` pixels, one byte each (coverage), or with
`color` and a glyph with colour layers (COLR version 0) or a PNG image (`sbix`, as Apple Color
Emoji has, or `CBDT`), four (premultiplied blue, green, red, alpha). A PNG glyph is scaled down
from the font's nearest image that is no smaller, each pixel the average of what it covers. It is drawn with its top-left pixel `left` pixels right of the pen and `top` pixels
above the baseline. `bitmap.pgm()` writes it as a plain PGM image, for tests and for looking.

Text is positioned to a quarter of a pixel: `font.subpixel(x)` splits a device position into
the whole pixel and one of `SUBPIXEL_STEPS` (4) steps, and the glyph is rendered at the step's
fraction. `COLR` version 1 and SVG glyphs are not drawn in colour yet; such a glyph comes out
as its outline's coverage, when it has one.

## Atlases

An `Atlas` packs small images, a byte or four a pixel, on shelves: rows as tall as their
tallest image, filled left to right, with a pixel between images. When an image does not fit
it grows, doubling a side at a time up to `max_size`; at that size, what the last two frames
did not use is taken out and the rest packed again, tallest first. One of more than 4,194,304
pixels that images used in the last 300 frames fill no more than a quarter of halves a side.

| | |
|---|---|
| `font.Atlas.new(width, height, bytes_per_pixel: 1, max_size: 4096)` | An empty atlas |
| `atlas.insert(key, width, height, pixels)` | The image's `Tile` (`x`, `y`, `width`, `height`), packed now or found; `None` when it cannot fit at `max_size` |
| `atlas.get(key)` | The tile of an image put in before, marked as used this frame |
| `atlas.end_frame()` | Ends a frame, for eviction by use |
| `atlas.take_dirty()` | The tiles written since the last call, to upload |
| `atlas.pixels`, `width`, `height`, `generation`, `len()` | The texture; `generation` changes when the atlas grew, shrank or was packed again, and the renderer uploads all of it |

`GlyphCache` puts the two together for a renderer: `cache.sprite(f, glyph, size, scale, x,
oblique: false)` renders a glyph once for each font, device size, subpixel step and slant, packs it into the coverage
atlas `alpha` (512 by 512 to start) or, in colour, the atlas `color`, and gives a `Sprite`: its
`tile`, and `left` and `top` from the whole pixel of the pen. A space has an empty tile. A glyph
an atlas dropped is rendered again when it is next asked for. A glyph's key is numbers alone
(font, glyph, device size in 4096ths of a pixel, subpixel step, slant), so a frame's lookups
make no text; sizes nearer than a 4096th of a pixel are drawn by the same rendering.

## Tests

The programs `compiler/tests/programs/std_font_shape.uni`, `std_font_render.uni`,
`std_font_atlas.uni` and `std_text_cache_keys.uni` (the caches' keys) hold snapshots, with subsets of Noto fonts made by
`compiler/tests/fonts/make_fonts.py` (SIL Open Font License) and a colour font it draws:

- shaping: glyph ids, clusters, advances, offsets and unsafe-to-break flags for Latin
  (ligatures, kerning, features turned off, a range with context), Arabic (joining, the lam-alef
  ligature, a word shaped with the one before as context, a forced direction), Hebrew with
  points, Devanagari (a reordered vowel sign and conjuncts) and Chinese from a CFF font; loading
  from memory and from a collection; errors;
- rendering: a PGM dump, CRC-32 checksums at sizes, at a scale factor, at the four subpixel
  steps and moved up, a CFF glyph, a colour glyph with a row of its BGRA pixels, a space;
- atlases: shelf packing, growth, eviction and packing again, dirty tiles; the glyph cache;
  fallback across Latin, Arabic and Hebrew fonts; the shaping cache over frames.

`std_font_unicode.uni` puts the module together with `unicode` as a line layout will: a paragraph
cut by `script_runs` and the bidi levels, each piece shaped in its direction, in visual order.

Each runs in a debug build in `examples.rs`, and under AddressSanitizer and UndefinedBehavior
Sanitizer with gcc and clang. `compiler/tests/font.rs` builds them for aarch64 with a cross
compiler and runs them under qemu, where the toolchain is installed, and checks the builds that
cannot have the libraries.

## What is not here yet

Finding system fonts other than through CoreText (fontconfig, Android's font list; `ui` finds
macOS's, [ui.md](ui.md#text)), fonts whose outlines FreeType does not read (Apple's `hvgl`, as
PingFang has), hinting, colour glyphs in COLR version 1 or SVG, glyph outlines, and CoreText
rendering on Apple systems.
