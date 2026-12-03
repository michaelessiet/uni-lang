# Vendored C and C++ libraries

The standard library compiles these into the programs that import the modules built on them,
through the same native-code mechanism packages use (SPEC.md section 12.1, "Native code";
[decision 0018](../../docs/decisions/0018-native-sources.md)). Nothing here is installed on the
machine, and nothing else of the compiler uses them.

| Library | Version | Licence | Used by | Upstream |
|---|---|---|---|---|
| HarfBuzz | 15.2.0 | Old MIT ([harfbuzz/COPYING](harfbuzz/COPYING)) | `std font`: shaping | https://github.com/harfbuzz/harfbuzz, release archive `harfbuzz-15.2.0.tar.xz`, SHA-256 `e2ec49090744383cdbe7df808c1cedaafba06a97be8dc4211fe546ba585f12cb` |
| FreeType | 2.15.0 | FreeType Licence ([freetype/docs/FTL.TXT](freetype/docs/FTL.TXT)), chosen of its two (see [freetype/LICENSE.TXT](freetype/LICENSE.TXT)) | `std font`: rendering glyphs | https://github.com/freetype/freetype (the official mirror), tag `VER-2-15-0`, commit `37515cf56ba3349656049edbed89ffc6f6466f2d` |
| Noto Sans | 2.015 | SIL Open Font License 1.1 ([fonts/OFL.txt](fonts/OFL.txt)) | `std ui`: its default font | https://github.com/notofonts/notofonts.github.io, commit `2a83f656053d14731e6b5b1596639bffe67c5ef3`, `NotoSans-Regular.ttf` and `NotoSans-Bold.ttf` (SHA-256 in `fonts/make_fonts.py`) |

Each copy is a part of its release, unchanged: the files that `std font` compiles
(`compiler/std/native/font.toml`) and every file they include, the public headers, and the
licences. Tests, tools, build files and the modules that are not built are left out. In
numbers: HarfBuzz is 351 files and 5.4 MB, FreeType 254 files and 4.4 MB.

- **HarfBuzz** is compiled as its amalgamation `harfbuzz.cc`, cut into the four parts in
  `harfbuzz/parts/` so that they compile in parallel, with `-fno-exceptions -fno-rtti
  -fno-threadsafe-statics`, so that it needs no C++ runtime library and links with the C
  compiler. Its own OpenType font functions are used (not `hb-ft`), so shaping does not
  depend on FreeType.
- **FreeType** is compiled as its TrueType, CFF, SFNT, PostScript-helper and anti-aliasing
  modules (`compiler/std/native/ft_modules.h`), with its default options less zlib, OT-SVG,
  Mac resource forks and the bytecode interpreter (`compiler/std/native/ft_options.h`):
  glyphs are rendered unhinted, at subpixel positions.

A program built with `std font` contains code of both libraries. The FreeType Licence asks
that its documentation say so: *Portions of this software are copyright © 2026 The FreeType
Project (https://freetype.org). All rights reserved.* HarfBuzz's licence asks that its
copyright notice and permission notice be kept with the code, as `harfbuzz/COPYING` keeps
them.

- **Noto Sans** is cut down by [fonts/make_fonts.py](fonts/make_fonts.py) (with fontTools) to
  Basic Latin, Latin-1, Latin Extended-A and the punctuation interfaces use, unhinted, with
  the kerning, ligature and mark features of those alphabets: 28,988 bytes for the regular
  face and 28,984 for the bold, kept as `NotoSansUI-*.ttf` and as the C arrays of
  `fonts/ui_font.c`, which `compiler/std/native/ui.toml` compiles into programs that import
  `ui`. The script checks the sources' hashes and gives the same bytes each time.

## Where `uni` finds them

The vendored sources are not built into the `uni` executable. It looks, in order, at
`$UNI_THIRD_PARTY`; at `third_party` beside the executable; at `../lib/uni/third_party` from
it, where `install.sh` puts this folder from the release archive; and at this folder, in the
source tree the executable was built from.

## Updating

[update.sh](update.sh) fetches the pinned releases, checks the archive's hash or the tag's
commit, copies in what is needed by following the compiler's dependency lists (`-MM`), cuts
`harfbuzz.cc` into its parts, and checks that every part, module and `font.c` compiles from
the copies alone. To move to a new release, change the version and hash or commit at its
top, run it, run `cargo test --release --test font` and the `std_font_*` programs (glyph ids
and rasterization may change, and the snapshots with them), and update the table above.
