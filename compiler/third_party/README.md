# Vendored C and C++ libraries

The standard library compiles these into the programs that import the modules built on them,
through the same native-code mechanism packages use (SPEC.md section 12.1, "Native code";
[decision 0018](../../docs/decisions/0018-native-sources.md)). Nothing here is installed on the
machine, and nothing else of the compiler uses them.

| Library | Version | Licence | Used by | Upstream |
|---|---|---|---|---|
| HarfBuzz | 15.2.0 | Old MIT ([harfbuzz/COPYING](harfbuzz/COPYING)) | `std font`: shaping | https://github.com/harfbuzz/harfbuzz, release archive `harfbuzz-15.2.0.tar.xz`, SHA-256 `e2ec49090744383cdbe7df808c1cedaafba06a97be8dc4211fe546ba585f12cb` |
| FreeType | 2.15.0 | FreeType Licence ([freetype/docs/FTL.TXT](freetype/docs/FTL.TXT)), chosen of its two (see [freetype/LICENSE.TXT](freetype/LICENSE.TXT)) | `std font`: rendering glyphs | https://github.com/freetype/freetype (the official mirror), tag `VER-2-15-0`, commit `37515cf56ba3349656049edbed89ffc6f6466f2d` |
| Vulkan-Headers | 1.3.275 | Apache 2.0 ([vulkan/LICENSE.md](vulkan/LICENSE.md), [vulkan/LICENSES/Apache-2.0.txt](vulkan/LICENSES/Apache-2.0.txt)) | `std ui.gpu`: the Vulkan backend's C side compiles against them | https://github.com/KhronosGroup/Vulkan-Headers, tag `v1.3.275`, commit `acfab6aba75fef5a054ad0e30e4a73081ad38492` |
| tree-sitter | 0.26.13 | MIT ([tree-sitter/LICENSE](tree-sitter/LICENSE)); its Unicode headers from ICU under the Unicode licence ([tree-sitter/lib/src/unicode/LICENSE](tree-sitter/lib/src/unicode/LICENSE)) | `std treesitter`: parsing, incremental reparsing and queries | https://github.com/tree-sitter/tree-sitter, tag `v0.26.13`, commit `d97971e24500218865c05ed1febdee2acf41bae1` |
| tree-sitter-json | 0.24.8 | MIT ([tree-sitter-json/LICENSE](tree-sitter-json/LICENSE)) | `std treesitter`: the JSON grammar it comes with | https://github.com/tree-sitter/tree-sitter-json, tag `v0.24.8`, commit `ee35a6ebefcef0c5c416c0d1ccec7370cfca5a24` |
| Lucide | 1.87.0 | ISC ([lucide/LICENSE](lucide/LICENSE)) | `std ui`: its icons, as SVG path data in `compiler/std/ui/icons.uni` | https://github.com/lucide-icons/lucide, commit `63ca41480af7e4a76d8d3484b9f61fcf96d90f9a`, `icons/*.svg` |
| musl | 1.2.4 | MIT ([musl/COPYRIGHT](musl/COPYRIGHT)) | `math`: `sin`, `cos`, `tan`, `atan2`, `exp`, `ln` and `pow`, as `compiler/src/runtime_math.h` | https://musl.libc.org, release archive `musl-1.2.4.tar.gz`, SHA-256 `7a35eae33d5372a7c0da1188de798726f68825513b7ae3ebe97aaaa52114f039` |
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

- **The Vulkan headers** are `vulkan_core.h`, `vk_platform.h` and the video codec headers
  `vulkan_core.h` includes, 1.1 MB, which `compiler/std/native/gpu.c` compiles against with
  `VK_NO_PROTOTYPES`: it loads Vulkan itself (`libvulkan.so.1`) with `dlopen` when a program
  opens a device, so programs build where Vulkan is not installed and nothing is linked.

- **tree-sitter** is compiled as its single-file build `lib/src/lib.c` (824 KB of sources,
  about 180 KB of code), with the JSON grammar's generated `parser.c`, into programs that
  import `std treesitter` (`compiler/std/native/treesitter.toml`); its WebAssembly store is
  compiled out, as it is unless `TREE_SITTER_FEATURE_WASM` is defined. Other grammars are a
  program's own: their `parser.c` and `scanner.c` go in its `[native]` table.

- **Noto Sans** is cut down by [fonts/make_fonts.py](fonts/make_fonts.py) (with fontTools) to
  Basic Latin, Latin-1, Latin Extended-A and the punctuation interfaces use, unhinted, with
  the kerning, ligature and mark features of those alphabets: 28,988 bytes for the regular
  face and 28,984 for the bold, kept as `NotoSansUI-*.ttf` and as the C arrays of
  `fonts/ui_font.c`, which `compiler/std/native/ui.toml` compiles into programs that import
  `ui`. The script checks the sources' hashes and gives the same bytes each time.

- **Lucide**'s icons are not copied as files: [lucide/make_icons.py](lucide/make_icons.py)
  fetches the SVG of each icon `ui.Symbol` names from the pinned commit and writes its shapes
  as path data into `compiler/std/ui/icons.uni`, which is compiled into `uni` with the rest of
  the standard library. Lucide is ISC-licensed; a few of its icons came from Feather, under
  MIT, as its `LICENSE` says. To add an icon, add a line to the script's list and run it.

## Where `uni` finds them

The vendored sources are not built into the `uni` executable. It looks, in order, at
`$UNI_THIRD_PARTY`; at `third_party` beside the executable; at `../lib/uni/third_party` from
it, where `install.sh` puts this folder from the release archive; and at this folder, in the
source tree the executable was built from.

## Updating

[update.sh](update.sh) fetches the pinned releases, checks the archive's hash or the tag's
commit, copies in what is needed by following the compiler's dependency lists (`-MM`), cuts
`harfbuzz.cc` into its parts, and checks that every part, module, `font.c` and `gpu.c`
compiles from the copies alone. To move to a new release, change the version and hash or commit at its
top, run it, run `cargo test --release --test font` and the `std_font_*` programs (glyph ids
and rasterization may change, and the snapshots with them), and `cargo test --release --test
gpu` with the `ui_gpu` and `ui_render` programs for the Vulkan headers, and update the table
above.

- **musl**'s maths is not copied as files: [musl/make_math.py](musl/make_math.py) takes the 22
  sources that seven functions of `math` need from the release archive, changes only their names,
  and writes them as `compiler/src/runtime_math.h`, a part of the runtime. The code is by Sun
  Microsystems and Arm, whose notices stay in it.
