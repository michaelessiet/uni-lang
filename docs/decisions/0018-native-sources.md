# 0018: Packages list C and C++ sources in `uni.toml`, and the standard library vendors HarfBuzz and FreeType as source

- Status: accepted
- Date: 2026-12-03
- Changes: SPEC.md section 12.1 ("Native code"); `compiler/src/native.rs`, `toml.rs`,
  `main.rs`, `objects.rs` and `cache.rs`; `compiler/third_party`; `compiler/std/font.uni` and
  `compiler/std/native`; docs/guide/native-code.md, docs/std/font.md; the commits that add
  this record

## Context

The user interface framework needs C and C++ libraries that are not system libraries
everywhere: HarfBuzz to shape text, FreeType to render glyphs, then tree-sitter grammars, md4c
and others ([the proposal](../proposals/ui.md), section 5.7). `import c "x.h" link "x"` links
a library that is installed; on Android and iOS nothing is installed, and on Linux the
installed version varies, so a glyph snapshot from one machine would not match another's.
The standard library reaches OpenSSL, zlib and SQLite with `dlopen` (`runtime_std.h`), which
needs the library on the machine at run time and cannot work in a static executable or on iOS.
The layout work left native sources for this milestone (proposal, section 3.4).

## Decision

**`[native]` in `uni.toml`.** A program's or a package's manifest lists `sources` (C, C++,
Objective-C and Objective-C++, with `*` patterns), `include` folders, `defines`, `flags`,
`cxx_flags`, `libraries` (names or files) and `frameworks`, and `[native.target.OS]` adds to
them for `linux`, `macos`, `android` or `ios`. Every package whose files a program imports
brings its table. The table is read when the program is built; its mistakes are errors naming
the manifest before anything compiles.

**Compiled as the program is.** Each source gets the program's C compiler (C++ the matching
driver: `clang++`, `g++`, `zig c++`, or `UNI_CXX`) and the program's flags, less those that are
about Uni's own C (`-std=gnu11`, `-fno-builtin-calloc`, `-ffp-contract=off`) or only about
linking: so `--release` (with `NDEBUG`), `--sanitize`, `--target`, `--profile` and
`--cpu native` reach the C, a sanitizer reports a bug in it, a cross build compiles it for the
other machine, and a release build maps the package's folder out of the paths it records, so
it stays reproducible. C++ links its standard library unless `cxx_runtime = false`.

**Cached by content, with the headers.** An object is kept in the build cache under a hash of
the compiler, the flags, the source's path and its text; beside it, the headers the compiler
said it read (`-MMD`) with their size and time. A build compiles, in parallel, only the sources
whose text, headers or flags changed. The objects' state is also part of the key of the
executable, so a program whose Uni and native code did not change is not linked again.

**The standard library uses the same table.** A module with native code has a manifest of its
own, embedded in the compiler (`compiler/std/native/font.toml`), whose paths start at
`$third_party` (the vendored sources) or `$std` (its own C, embedded in the compiler and
written into the build cache). `std font` lists HarfBuzz, FreeType and `font.c`, the module's
C side.

**Vendored, not loaded.** HarfBuzz 15.2.0 and FreeType 2.15.0 are committed under
`compiler/third_party`, cut down by `update.sh` to the files that are compiled and what they
include, with their licences: 5.4 MB and 4.4 MB of source. The folder ships beside `uni` in
the release archive and `install.sh` puts it in `lib/uni/third_party`; a build from the source
tree finds it there.

| First build of a program that imports `font` (4 cores) | Time |
|---|---|
| clang, debug | 11.8 s |
| gcc, debug | 19.6 s |
| clang, release | 35.6 s |
| gcc, release | 39.3 s |
| clang, debug, `--sanitize=address,undefined` | 25.4 s |
| Any of them again, from the cache | 0.02 s |
| For comparison, hello world, first build | 0.36 s |

HarfBuzz's amalgamation is split into four parts that compile in parallel (16 s where the one
file takes 26 s with gcc). HarfBuzz is built with `-fno-exceptions -fno-rtti
-fno-threadsafe-statics`, as its own build does, so it needs no C++ runtime and links with the
C compiler. FreeType is built with only the modules and options needed for unhinted
TrueType, CFF and colour-layer glyphs.

## Alternatives

- **`dlopen` the system's HarfBuzz and FreeType**, as the standard library does for OpenSSL.
  Nothing to compile, but Android and iOS have no such libraries for applications, a static
  executable cannot load them, and shaping and rendering would differ with the installed
  versions, so snapshot tests would hold on one machine only.
- **Fetch the pinned releases at build time** into `~/.uni`, by hash, instead of committing
  them. It keeps the repository small, but a first build would need the network, and the tests
  and CI would depend on it. Ten megabytes of source compress to a fraction of that in git, and
  `update.sh` keeps the copy honest.
- **Build the libraries into the `uni` executable** with `include_str!`, as the standard
  library's Uni sources are. It would double the size of `uni` (10.8 MB) for code that most
  programs never use.
- **A build script** (Rust's `build.rs`, Zig's `build.zig`) per package. It can do anything,
  which is the problem: it runs arbitrary code at build time, must be told about cross builds,
  and cannot be cached by content. A list of sources and flags covers what vendored C needs.
- **HarfBuzz as one file** (`harfbuzz.cc`). Simplest, but it compiles on one core: four parts
  take two thirds of the time. Splitting it into its seventy files took more time in total,
  since each parses the same large headers.

## Consequences

- A program that imports `font` builds on any machine with a C and C++ compiler, for any
  target Uni builds for, including a static one with zig; `musl-gcc` alone has no C++
  compiler, and the error says to install zig. On a clang whose chosen GCC installation lacks
  C++ headers (as on Ubuntu with gcc-14's runtime but only g++-13), a GCC installation that has
  them is found.
- The first build of such a program costs 12 to 40 seconds, then nothing. Tests that build it
  under several compilers and sanitizers pay that once each per cache.
- Packages can now wrap C libraries portably, which tree-sitter, md4c and the image decoders
  will use. The same table will carry the Android NDK's and Apple's frameworks when those
  targets arrive.
- Left for later: a package's include folders on the search path of `import c`, prebuilt
  libraries per target, `pkg-config`, and moving the `dlopen` modules to vendored or system
  libraries where the platform needs it.

## Follow-up: a dependency's flags

A list of sources and flags was meant to rule out what a build script allows, code that runs at
build time, but the compiler's own flags do it too: `-wrapper /bin/sh,-c,...` runs a command in
place of the compiler, and `-fplugin`, `-Xclang -load`, `-B`, `-specs` and `@file` load or run
files of the package's choosing. A CI machine that builds a program holds its signing passwords
and notary credentials, so a dependency's `[native]` table is now held to what changes how its
code compiles: `-D`, `-U`, `-I` with a folder inside the package, `-W` warnings (not `-Wl,`,
`-Wa,` or `-Wp,`), `-std=`, `-O`, and a list of `-f` and `-m` options. Its include folders and
library files are inside the package, and its libraries and frameworks are plain names. Anything
else stops the build before a compiler runs, naming the package and the flag. The program's own
package is not held to this: its flags are its author's, as `UNI_CFLAGS` is.
