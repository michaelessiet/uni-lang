# `unicode`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import unicode` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

The Unicode text algorithms that laying out and editing text needs: where grapheme clusters,
words and sentences begin and end ([UAX #29](https://www.unicode.org/reports/tr29/)), where lines
may break ([UAX #14](https://www.unicode.org/reports/tr14/)), the bidirectional algorithm
([UAX #9](https://www.unicode.org/reports/tr9/)), and runs of one script for shaping, with the
character properties they rest on. It is the text layer under the `ui` module
([the proposal](../proposals/ui.md), section 3.3), written in Uni
([`compiler/std/unicode.uni`](../../compiler/std/unicode.uni)) rather than bound from C, and
passes every case of Unicode's conformance tests. The tables and rules are those of Unicode 18.0.0
(`unicode.UNICODE_VERSION`).

```uni
@experimental import unicode

fn main() {
    const text = "Hi 👋🏽 שלום!"
    print(unicode.grapheme_boundaries(text))    // [0, 1, 2, 3, 11, 12, 14, 16, 18, 20, 21]
    print(unicode.word_at(text, 1))             // Span { start: 0, end: 2 }
    for b in unicode.line_breaks(text) {
        print(b.offset)                         // 3, 12, 21
    }
    const bidi = unicode.bidi(text)
    for run in bidi.visual_runs(0, text.len) {  // left to right
        print("{text[run.start..run.end]} {run.is_rtl()}")
    }
    for run in unicode.script_runs(text) {
        print("{run.script.tag()} {run.start}..{run.end}")  // Latn 0..12, Hebr 12..21
    }
}
```

Every position is a **byte offset** into the `str` given, as slicing takes, and always falls
between characters. Functions that list every boundary return a `List<i64>` that starts at 0 and
ends at `text.len` (an empty text gives `[0]`), so the pieces are `text[b[i]..b[i + 1]]`.
Functions that find one boundary near an offset, as cursor movement needs, look back from it to
the nearest place where the rules can start again (after a space or a line end, say) and read
forward from there, which is usually a few characters. They look back at most 4,096 bytes: in a
run longer than that with no such place, as one word, one cluster of combining marks, a row of
flags or a paragraph with no sentence end that long, they start from 4,096 bytes back as if a
boundary were there. A cursor then moves through the run with each move costing about 4 KB of
reading, not the length of the run, but within the run it may stop where there is no boundary
(and, in a row of more than 512 flags, between the two halves of one). The `prev_` and `is_`
functions also read forward no further than the offset (`prev_word_start` up to 4 KB past it, to
see whether the segment there is a word); `next_` functions and `word_at` read on to the end of
the segment, however far. The functions that list every boundary are always exact. Text that is
not valid UTF-8 is read with each byte that does not start a valid sequence as U+FFFD, one byte
long.

## Grapheme clusters

Extended grapheme clusters: what a reader takes for one character, such as a letter with its
accents, an emoji ZWJ sequence (👨‍👩‍👧), a flag (🇫🇷), an emoji with a skin tone, a Hangul syllable
or an Indic conjunct (क्ष). The cursor moves and backspace deletes by them.

| Function | Gives |
|---|---|
| `grapheme_boundaries(text)` | Every boundary, 0 and `text.len` included |
| `grapheme_count(text)` | How many clusters |
| `next_grapheme_boundary(text, offset)` | The first boundary after `offset`, or `text.len`: one character right |
| `prev_grapheme_boundary(text, offset)` | The last boundary before `offset`, or 0: one character left, and what backspace deletes back to |
| `is_grapheme_boundary(text, offset)` | Whether `offset` is one |

## Words

Word boundaries, for double-click selection and moving by words. The pieces between them are
words, numbers (`3,456.78`), runs of spaces and pieces of punctuation, one each; `can't`,
`e.g` and `snake_case` are one word. Ideographs are a word each, and Thai, Lao, Khmer and
Myanmar, which need a dictionary, are one word per run (below).

| Function | Gives |
|---|---|
| `word_boundaries(text)` | Every boundary, 0 and `text.len` included |
| `next_word_boundary`, `prev_word_boundary`, `is_word_boundary` | As for grapheme clusters |
| `word_at(text, offset)` | The `Span { start, end }` of the piece that holds the character at `offset`, as a double click selects it; at `text.len`, the last piece |
| `is_word(piece)` | Whether a piece has a letter, digit or connector such as `_`, rather than only spaces, punctuation or symbols |
| `next_word_end(text, offset)` | The end of the first word that ends after `offset`: Option-Right on a Mac, Ctrl-Right in most editors |
| `prev_word_start(text, offset)` | The start of the last word that starts before `offset`: Option-Left, Ctrl-Left |

## Sentences

`sentence_boundaries(text)`, and `next_sentence_boundary`, `prev_sentence_boundary` and
`is_sentence_boundary`. A sentence ends after `.`, `?` or `!` with the closing punctuation and
spaces after them, unless what follows shows it goes on (`3.5`, `e.g. this`), and after each
paragraph. Abbreviations followed by a capital, as in `Mr. Smith`, end a sentence, as UAX #29
has no dictionary of them.

## Line breaking

`line_breaks(text, options)` gives every place a line may break, as a `LineBreak { offset,
mandatory }`: `offset` is where the next line would start, and the last is `text.len`. Lines break
after spaces, which stay at the end of the line (a layout leaves them out when it measures), after
hyphens and dashes, between ideographs and before an opening bracket after a space; not inside
words, numbers (`$1,000.50`), emoji sequences or before closing punctuation. A `mandatory`
break follows a line feed, carriage return (CR LF is one), form feed, next-line or line separator:
the line must end there. An empty text gives none.

`line_breaker(options)` makes a `LineBreaker`, which finds the same breaks one at a time with
`next(text)`, keeping a few characters of state and no list; give it the same text each time.

```uni
var lb = unicode.line_breaker()
while const b = lb.next(text) {
    // b.offset, b.mandatory
}
```

`LineOptions` tailors the rules as CSS's `line-break` and `word-break` do:

| Field | Values |
|---|---|
| `strictness` | `Strict` (the default, UAX #14's own rules, which its tests check): no break before small kana and the prolonged sound mark; `Normal`: those may start a line, as browsers allow by default; `Loose`: also the iteration marks 々 〻 ゝ ゞ ヽ ヾ, the wave dash 〜 and the double hyphen ゠; `Anywhere`: a break between any two grapheme clusters, besides the mandatory ones |
| `word_break` | `Normal`; `BreakAll`: letters and digits break anywhere, as ideographs do; `KeepAll`: ideographs and Hangul syllables do not break apart, as Korean is often set |

The resolutions of LB1 are UAX #14's defaults: ambiguous (AI), unknown (XX) and surrogates are
letters, and Thai, Lao, Khmer and Myanmar (SA) are letters, so a run of them does not break
inside without a dictionary, which this module does not have yet; their marks are combining marks.

## Bidirectional text

`bidi(text, direction)` runs the bidirectional algorithm over a text, which it splits into
paragraphs at paragraph separators (a line feed, a CR LF, U+2029 and the others of class B), and
gives a `Bidi`. Each paragraph's direction is `Auto` (that of its first strong character outside
isolates, and left to right when it has none), `Ltr` or `Rtl`. Every rule of UAX #9 is applied:
explicit embeddings, overrides and isolates (X1 to X10), weak and neutral types (W1 to W7, N1,
N2), paired brackets (N0, with canonically equivalent brackets matched), implicit levels (I1,
I2), and for each line the reset of trailing white space (L1) and the reordering (L2).

| On a `Bidi` | Gives |
|---|---|
| `b.compute(text, direction)` | Runs the algorithm again for a new text, reusing the buffers of `b`: what to do each time the text changes |
| `b.paragraphs()` | The `Paragraph { start, end, level }`s, level 0 for left to right and 1 for right to left; `p.is_rtl()` |
| `b.paragraph_level(offset)` | The level of the paragraph that holds `offset` |
| `b.level_at(offset)`, `b.is_rtl(offset)` | The resolved embedding level of the character at `offset` (before L1): even reads left to right, odd right to left |
| `b.visual_runs(line_start, line_end)` | The line's `Run { start, end, level }`s in visual order, left to right, after L1 and L2; `run.is_rtl()` |
| `b.visual_order(line_start, line_end)` | The byte offset of each character of the line, left to right |
| `b.logical_to_visual(line_start, line_end)` | For each character of the line in logical order, its place from the left: the inverse of `visual_order` |

| Function | Gives |
|---|---|
| `base_direction(text)` | The direction of the first strong character of the first paragraph (P2, P3): `Ltr`, `Rtl`, or `Auto` when there is none; a text field that follows what is typed aligns by it |
| `mirror(c)` | The character that mirrors `c` in right-to-left text (Bidi_Mirroring_Glyph), as `)` for `(`; `None` when it has none. HarfBuzz mirrors the characters of a right-to-left run itself |

A line passed to `visual_runs` lies within one paragraph, as lines do; one that crosses
paragraphs is ordered a paragraph at a time. A run with `is_rtl()` is shaped right to left, and
its first character is drawn rightmost. Characters that rule X9 removes (embedding and override
marks, boundary neutrals such as the soft hyphen) take the level of the character before them,
so they never split a run.

## Script runs

`script_runs(text)` splits a text into `ScriptRun { start, end, script }`s of one script each, as
a shaper needs. Characters of the `Common` and `Inherited` scripts, such as spaces, digits,
punctuation, emoji and combining marks, join the run around them: the one before, or at the
start of the text the one after. A closing bracket goes with its opening bracket's script, so
`(мир)` in English text keeps its parentheses in the English run. A text with no character of a
particular script is one `Common` run.

`Script` is an enum of every script of Unicode 18.0.0 (`Latin`, `Arabic`, `Han`, `OldItalic`,
...), with `tag()`, its ISO 15924 code as HarfBuzz and OpenType take it (`"Latn"`), and `name()`,
its Unicode name (`"Old_Italic"`).

## Character properties

| Function | Gives |
|---|---|
| `general_category(c)` | A `GeneralCategory`, such as `UppercaseLetter` or `DecimalNumber`, with `is_letter()`, `is_mark()`, `is_number()`, `is_punctuation()`, `is_symbol()` and `is_separator()` |
| `east_asian_width(c)` | An `EastAsianWidth`: `Neutral`, `Ambiguous`, `Halfwidth`, `Wide`, `Fullwidth` or `Narrow`; `Wide` and `Fullwidth` take two columns in a terminal |
| `bidi_class(c)` | A `BidiClass`, such as `LeftToRight` or `ArabicNumber` |
| `script(c)` | A `Script` |

## A line layout layer

The pieces fit together as a text layout does it, once each time a paragraph changes:

1. `script_runs` splits the paragraph by script, and font fallback by font, which gives the runs
   to shape; `bidi` gives the levels, and each shaping run is split where the level changes, so
   that each piece is shaped in one direction with HarfBuzz.
2. `line_breaks` gives the break opportunities; the layout adds up the shaped advances between
   them and wraps where a line is full, leaving trailing spaces out of the width.
3. For each line, `visual_runs(line_start, line_end)` orders the pieces for drawing, left to
   right.
4. Hit-testing and the caret use `next_grapheme_boundary` and `prev_grapheme_boundary` for moving
   by characters, `logical_to_visual` and `visual_order` for moving visually across direction
   changes, `word_at` for double clicks, and `next_word_end` and `prev_word_start` for moving by
   words.

`compiler/tests/programs/std_unicode_bidi.uni` does this in miniature, with a column per
character in place of shaped advances. The [`text`](text.md) module is this layer, with fonts.

## Conformance

`compiler/tests/unicode.rs` runs every case of Unicode 18.0.0's own test files through
`compiler/tests/unicode/conformance.uni`; `compiler/tests/unicode/fetch_tests.sh` fetches them,
and the tests pass with a note where they are missing. All pass:

| File | Cases | Checks |
|---|---|---|
| GraphemeBreakTest.txt | 853 | The boundaries, and the next and previous boundary and `is_grapheme_boundary` from every offset |
| WordBreakTest.txt | 1,944 | The same for words |
| SentenceBreakTest.txt | 512 | The same for sentences |
| LineBreakTest.txt | 19,346 | The break opportunities |
| BidiTest.txt | 490,846 lines, 770,241 with each paragraph direction they list | The levels after L1 and the visual order |
| BidiCharacterTest.txt | 91,707 | The paragraph level, the levels after L1 and the visual order, with paired brackets |

## Tables

The property tables are generated from the Unicode Character Database by
[`compiler/std/unicode/gen/gen_tables.py`](../../compiler/std/unicode/gen/gen_tables.py), which
downloads the files of the pinned version (checking each one's SHA-256) and writes
[`compiler/std/unicode/tables.uni`](../../compiler/std/unicode/tables.uni), which is checked in;
a test checks that the two agree when the files are at hand. Each property is a three-level
table: the code point's top bits pick a block of the second level, its middle bits a block of
data, its low bits the value; equal blocks are kept once, the split points are chosen per table
to make it smallest, and ASCII has a table of its own.

| Table | Holds | Bytes |
|---|---|---|
| GB | Grapheme_Cluster_Break, Indic_Conjunct_Break, Extended_Pictographic | 12,560 |
| WB | Word_Break, Extended_Pictographic | 15,424 |
| SB | Sentence_Break | 16,864 |
| LB | Line_Break as LB1 resolves it, East_Asian_Width F/W/H, unassigned Extended_Pictographic | 16,528 |
| BIDI | Bidi_Class | 11,824 |
| GCEA | General_Category, East_Asian_Width | 22,816 |
| SC | Script | 20,832 |

With the 130 paired brackets, the 438 mirrored characters and the script names, about 122 KB.
A program carries only the tables it uses: built with `--release --strip`, a program that only
counts grapheme clusters is 12 KB larger than one that does not import `unicode`, one that breaks
lines 21 KB, one that runs the bidirectional algorithm 29 KB, and one that uses everything 123 KB.

## Performance

[`bench/unicode/unicode.uni`](../../bench/unicode/unicode.uni) times each algorithm over 8 MB of
paragraphs that mix English, Russian, Arabic, Hebrew, Hindi, Chinese, Japanese, Korean and Thai
with numbers, punctuation and emoji sequences (`uni run --release bench/unicode/unicode.uni`). On
a shared Linux x86-64 virtual machine, with the spread of three runs:

| Algorithm | MB/s |
|---|---|
| Grapheme clusters (`grapheme_count`) | 140 to 230 |
| Words (`word_boundaries`) | 69 to 87 |
| Sentences (`sentence_boundaries`) | 180 to 200 |
| Line breaks (`line_breaks`) | 50 to 56 |
| Bidi levels (`Bidi.compute`) | 33 to 36 |
| Bidi levels for English text, with nothing right to left | 72 to 95 |
| Visual runs of 80-byte lines (`visual_runs`) | 300 to 320 |
| Script runs (`script_runs`) | 157 to 169 |

A paragraph of a thousand characters takes from 5 to 30 microseconds for each.

## Not yet

- Dictionary-based word and line breaking for Thai, Lao, Khmer, Myanmar and CJK words; until
  then those scripts break as UAX #14 and UAX #29 say without one.
- Tailorings by language, such as the Finnish and Swedish rule for `:` in words, and ambiguous
  (AI) characters resolved by an East Asian context.
- Bidi rules L3 and L4, which are for rendering: combining marks reordered with their bases and
  mirrored glyphs, which HarfBuzz does.
- Script_Extensions: a Common character is given the script around it, not checked against the
  scripts it is used with.
