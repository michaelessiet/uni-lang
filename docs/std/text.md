# `text`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import text` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

Text laid out in lines: paragraphs of rich text set in fonts from a list, shaped, wrapped,
aligned, cut short and put in visual order, and the geometry editing needs on top of that:
hit-testing, carets, selection rectangles and cursor movement. It is the line layout of the
`ui` module ([the proposal](../proposals/ui.md), section 3.3), and usable on its own. Written
in Uni ([`compiler/std/text.uni`](../../compiler/std/text.uni)) over the two modules under it:
[`unicode`](unicode.md) finds the runs and the break opportunities, and [`font`](font.md)
shapes the runs with HarfBuzz.

```uni
@experimental import font
@experimental import text

fn main(): Result<void> {
    var fonts = text.Fonts {}
    _ = fonts.add(font.load("fonts/NotoSans-Regular.ttf")?)
    _ = fonts.add(font.load("fonts/NotoSans-Bold.ttf")?)
    _ = fonts.add(font.load("fonts/NotoSansArabic-Regular.ttf")?)
    var setter = text.Typesetter { fonts: fonts }
    const l = setter.layout("Hello مرحبا, world", text.Style { size: 16 }, text.Options { width: 120 })
    for line in l.lines {
        print("{line.start}..{line.end} at x {line.x}, baseline {line.baseline}")
        for run in line.runs {
            print("  font {run.font}, {run.glyphs.len} glyphs from x {run.x}, rtl {run.rtl}")
        }
    }
    const at = l.hit(30, 10)              // the caret position nearest a point
    const caret = l.caret(at.offset, at.upstream)
    print("caret at x {caret.x}, {caret.height} high")
    return
}
```

Positions in text are byte offsets, as `unicode` takes them; positions on screen are pixels
from the top left of the paragraph, y down.

## Why a module of its own

Line layout needs both `unicode` (script runs, bidi, line breaks, graphemes, words) and
`font` (shaping). Putting it in `font` would have tied shaping to the Unicode tables, which a
program that only shapes or renders glyphs does not need; putting it in `ui` would have kept
it from programs without a user interface, such as one that draws text into an image. `text`
sits between them: it imports both, and `ui` imports it.

## Fonts

`Fonts` holds the faces text is set in, grouped into families by `font.Font.family`, in the
order they were added. A style asks for a weight and a slant; `fonts.fallback(weight, italic)`
gives the nearest face of each family, family by family, as CSS's font matching chooses them:
the slant first, then the weight, looking heavier first for a weight above 500 and lighter
first below 400 (600 takes a 700 before a 400). That list is the fallback: each grapheme is
set in the first face of it that has all its characters (joiners, variation selectors and
other characters that are not drawn on their own do not count), a space, digit or punctuation
mark stays in the face before it when that face has it (unless that face is an emoji font,
whose space is as wide as an emoji), and a grapheme no face has goes to the
face before it, or the first, which draws its missing glyph. A character followed by U+FE0F,
which asks for it as an emoji, is set in the first face with colour glyphs that has it, where
there is one, not in an earlier face's plain shape of it. A line is as high as the first face
of each style on it: a face the text fell back to makes it higher only where its glyphs reach
further, and adds none of its own space between lines, so a line with an emoji or another
script is as high as the lines around it (`compiler/tests/programs/ui_text_fallback.uni`). `font.Font` has `weight` (100 to
900) and `italic` from the face's tables. Italic text set in a face that is not italic, as when a
family has no italic, is drawn as an oblique: its runs are marked `oblique`, and the renderer
slants their glyphs.

A style may name a family (`Style.family`): its faces then come first in the list, and the
others set what it lacks. The name is a family's own or an alias (`fonts.alias`), as CSS's
generic `monospace` is. A `Typesetter` with `families` set asks it for a family whose name
its fonts do not know, the first time a style asks: the faces it gives are added after the
others, and the name is made their alias. A window of `ui` gives the monospaced faces this
way, so they are read only when code is shown.

| | |
|---|---|
| `fonts.add(f)` | Adds a face; its index |
| `fonts.get(i)`, `fonts.len()` | A face, and how many |
| `fonts.fallback(weight, italic, family:)` | The faces chosen for a style, as indices; with `family`, that family's first |
| `fonts.alias(name, family)`, `fonts.has_family(name)` | Another name for a family, as `"monospace"`; whether a name is known |

## Styles, spans and options

A `Style` is what a piece of text is drawn in: `size` (pixels per em, 14 by default), `weight`
(400), `italic`, `color` (`0xRRGGBBAA`), `underline`, `strikethrough`, `language` (a BCP 47 tag
for local forms) and OpenType `features`. Size, weight, slant, language and features change
how text is shaped; colour and the lines are only drawn, and are the caller's to read back:
each glyph run says which span it is in.

A `Span` is bytes `start` to `end` of a paragraph in one style. Spans cover the text in order:
what they leave out goes with the span after it, the last reaches the end, and each keeps its
index, which the runs refer to. `text.Rich` makes a text and its spans a piece at a time:
`rich.push("bold", text.Style { weight: 700 })`.

`Options` say how a paragraph is laid out:

| Field | Default | Meaning |
|---|---|---|
| `width` | `None` | The width lines wrap at; `None` for no limit |
| `align` | `Start` | `Start`, `End` (by the paragraph's direction), `Left`, `Right`, `Center`, `Justify` |
| `direction` | `Auto` | Each paragraph's direction: from its first strong character, or `Ltr`, `Rtl` |
| `max_lines` | 0 | At most this many lines (0 for no limit); the last ends with `ellipsis` |
| `ellipsis` | `"…"` | What ends text cut short; `"..."` when no font has `…`; empty to cut without one |
| `keep_end` | 0 | How many characters at the end of a line that does not wrap stay when it is cut short: the ellipsis stands before them (`~/Co…/orchard`), and fewer stay where there is not room for all |
| `wrap` | `true` | Without it, lines end only at line breaks in the text, and one wider than `width` is cut short |
| `line_height` | 0 | Each line's height as a multiple of the size of the text on it; 0 for the fonts' own |
| `scale` | 0 | Device pixels per unit: when not 0, the space above and below each baseline is rounded up to whole device pixels, so that baselines fall on pixels |

## Laying out

`text.layout(fonts, mut shapes, text, spans, options)` lays out a paragraph, shaping through a
`font.ShapeCache`; a `Typesetter` does the same and keeps what it made (below). The steps:

1. **Itemize.** The text is cut where the script changes (`unicode.script_runs`), where the
   bidirectional level changes (`unicode.bidi`), and where a span's style shapes differently;
   each piece is cut again by font, a grapheme at a time, as above.
2. **Shape.** Each piece is shaped in its direction, script, language and features through
   the shaping cache, with the whole paragraph as context, so a piece cut out of an Arabic
   word still joins.
3. **Break.** The advance of the text before each byte is summed from the glyphs; lines are
   filled greedily at the break opportunities of `unicode.line_breaks`, leaving the spaces at
   the end of a line out of its width (they hang past it). A word wider than the line is cut
   between graphemes, as many as fit and at least one. A mandatory break (a line feed, CR LF,
   form feed, U+2028, U+2029, NEL) ends a line, and a text that ends with one has an empty last
   line, as an editor shows. A tab takes the room to the next tab stop of its line, the stops
   four of its font's spaces apart, and draws nothing; other control characters take no room.
4. **Cut short.** Past `max_lines`, or past `width` when lines do not wrap, the last line kept
   backs off a grapheme at a time until the ellipsis fits after it, and ends with the ellipsis
   in the paragraph's direction: at the right of English, the left of Hebrew. With `keep_end`, a
   line that does not wrap backs off before its last characters instead, and they follow the
   ellipsis.
5. **Order.** Each line's runs are put in visual order with `visual_runs`, pieces of a
   right-to-left run reversed; where a line cuts a piece at a glyph that is unsafe to break
   before, that part is shaped again with the line as its context.
6. **Measure.** A line's ascent and descent are the most of the fonts on it (ascent above,
   descent and line gap below), or with `line_height` the extra shared out above and below;
   an empty line takes its style's first font.
7. **Align.** Lines are placed in `width`, or in the widest line when there is none; `Justify`
   widens the spaces of every line but the last of a paragraph and those cut short.

The `Layout` has the `text`, its `spans`, its `lines`, its `width` (the widest line without
the spaces at line ends), its `height`, the first line's `baseline` (for aligning by
baselines), whether it was `truncated`, the width it was laid out in (`limit`), and the width
of its longest stretch with no place to break a line (`unbroken`): the least width it wraps in
without breaking a word.

A `Line` has its bytes `start` to `end` (its line break included), `content_end` (before the
spaces it ends with), `x` and `width` of its content after alignment, `top`, `height`,
`baseline`, `ascent` and `descent`, whether its paragraph is right to left (`rtl`), whether it
ends at a line break of the text (`hard`), whether it was cut short (`truncated`), and its
`runs` in visual order, left to right.

A `GlyphRun` is glyphs of one face and one span: `font` (an index into the `Fonts`) and
`font_id`, `size`, `span`, its bytes, `rtl`, its left edge `x` and `width`, its `glyphs`, and
whether it is the `ellipsis` and to be drawn `oblique`; and where a line under it and a line through it go
(`underline_y`, `strikeout_y`, their thicknesses), from the font. Each `Glyph` has its `id`,
its `cluster` (the byte it is drawn for), where it is drawn (`x`, on the baseline at `y`), the
pen position and its advance. `layout.decorations()` gives the lines under and through spans
that have them, one rectangle for each stretch of a line in one span, without the spaces that
hang at line ends.

## The typesetter

`Typesetter` lays out with its `fonts` and keeps two caches: its `shapes` (a
`font.ShapeCache`, by font, size, run and text) and its layouts, by text, spans (every part of
their styles, colour too) and options. `setter.layout(text, style, options)` and
`setter.layout_rich(text, spans, options)` give a `shared Layout`, found or made;
`setter.end_frame()` keeps what the frame did not use one frame more and then forgets it, as
GPUI's text system does, so steady frames lay out and shape nothing and the caches hold only
what is on screen. `hits`, `misses` and `len()` say how it does. A layout is looked up by a hash
of the numbers of its options and spans and of its text, made without making any text, and told
from another that hashes alike by comparing what each was laid out from, so the two are kept.

A typesetter's `find` (a `text.FindFace`, `fn(u32, i64, bool): font.Font?`) finds faces its
fonts lack as text needs them: before a layout it does not have, each character no face has,
or whose face is not near the style's weight (within 50) or slant, asks it once for a face
for that character, weight and slant, and the face it gives is added after the others
(`setter.cover(c, weight, italic)` asks for one character). A window on macOS finds the
system's fonts with one ([ui.md](ui.md#text)); with none, the fonts are all there is.

## Hit-testing, carets and selections

| On a `Layout` | Gives |
|---|---|
| `l.hit(x, y)` | The caret `Position` nearest a point: the grapheme boundary on the side of the grapheme the point is nearer, the line above or below when it is outside them |
| `l.offset_at(x, y)` | Its offset alone |
| `l.caret(offset, upstream)` | A `Caret { x, y, height, line }`: at the leading edge of the grapheme that starts at `offset` (its left in left-to-right text, its right in right-to-left), or the trailing edge of the one that ends there |
| `l.selection_rects(start, end)` | The rectangles that show bytes `start` to `end` selected: one for each stretch that is together on screen, so a selection that crosses a change of direction gives several on a line |
| `l.line_at(y)`, `l.line_of(offset, upstream)` | The line at a height, and the line of a caret |
| `l.move_visually(position, right)` | One grapheme left or right on screen |
| `l.move_lines(position, delta, x)` | Lines up or down, keeping to `x` |
| `l.line_start(line)`, `l.line_end(line)` | Where Home and End go |
| `l.move_selection(selection, motion, extend, x)` | A `Selection` after a `Motion`: `Left`, `Right`, `WordLeft`, `WordRight`, `Up`, `Down`, `LineStart`, `LineEnd`, `Start`, `End` |

Hit-testing works on each line's graphemes in visual order: the glyphs of each cluster, and a
cluster that stands for several graphemes (a ligature such as "ffi" or the lam-alef of
Arabic) shares its width among them, as browsers do.

**Affinity.** In mixed-direction text one offset can be drawn in two places: in `abc שלום`,
offset 4 is both after the space (the trailing edge of the space) and at the right end of the
Hebrew word (the leading edge of ש). A `Position` is an offset with `upstream`, which says
that the caret belongs to the grapheme before the offset; the same tells apart the end of a
wrapped line from the start of the next, which are the same offset. `move_visually` goes
through every place on screen once, giving the edge of the grapheme it went past, so moving
right through `abc שלום def` gives 0, 1, 2, 3, 4 (after the space), 10, 8, 6, 4 (before the
space after the Hebrew, drawn at its right), 13, 14, 15, 16. A `Selection` has an `anchor`, a
`focus` (where the caret is) and the focus's `upstream`.

Moving by words follows the text (`unicode.prev_word_start` and `next_word_end`), the other way
round in a right-to-left paragraph; moving by graphemes follows the screen.

## Editing

| Function | Gives |
|---|---|
| `text.replace(text, selection, with)` | An `Edit { text, selection }`: what is selected replaced, the caret after it |
| `text.delete_backward(text, selection, word:)` | What Backspace does: the selection, or the grapheme before the caret, or back to the start of the word |
| `text.delete_forward(text, selection, word:)` | What Delete does |
| `text.word_selection(text, offset)` | The word a double click selects |

## Tests

`compiler/tests/programs/std_text_layout.uni` holds layout snapshots in the default font of
`ui` with the test fonts of `std font` for Arabic, Hebrew and Chinese and a colour emoji:
wrapping, a word wider than the line, line breaks, CR LF and tabs, an empty text, truncation
(by lines, unwrapped, without an ellipsis, with three dots), the alignments and
justification, bidirectional lines in both paragraph directions, wrapped Arabic, Hebrew cut
short, fallback across five scripts and a character no font has, rich spans with sizes,
weights and lines, line heights, baselines on a pixel grid, and the cache.
`std_text_hit.uni` checks hit-testing, carets and selection rectangles across bidirectional
text in a left-to-right and a right-to-left paragraph, a ligature, graphemes of several
characters, several lines with affinity, moving a selection, and the edits. Both run in a debug
build in `examples.rs`, and under AddressSanitizer and UndefinedBehaviorSanitizer with gcc and
clang.

## Performance

[`bench/text/text.uni`](../../bench/text/text.uni) (`uni run --release
bench/text/text.uni`), on one core of a shared 2.1 GHz Xeon, release builds, with the spread
of three runs:

| | |
|---|---|
| A paragraph of 12,500 bytes (English with Arabic, Hebrew and Chinese phrases, 139 lines at 600 pixels), from nothing | 4.7 to 9 ms |
| The same at another width, its runs shaped already | 0.9 to 4.7 ms |
| The same again, from the typesetter's cache | 3 to 7 µs |
| 3,000 short labels (35 bytes each, wrapped at 150 pixels), from nothing | 40 to 70 ms: 13 to 23 µs each |
| The same 3,000 again, from the cache, a frame | 4.6 to 7.3 ms |

The numbers for a window of text elements in `ui` are in [docs/std/ui.md](ui.md).

## Not yet

- Hyphenation, and the soft hyphen shown at a break.
- Inline boxes for chips and images in a line, and a background per span.
- Line breaking by a dictionary for Thai, Lao, Khmer and Myanmar, which `unicode` does not have
  yet.
- Vertical text, and letter and word spacing.
- Moving by words on screen (visual word order) in mixed-direction text; words move in the
  order of the text.
- System fonts and their fallback lists elsewhere than macOS (fontconfig, Android's font
  list); on macOS `ui` finds them through CoreText with `find`.
