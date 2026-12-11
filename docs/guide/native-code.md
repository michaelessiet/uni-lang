# C and C++ in a package

A Uni program or package can carry C and C++ code of its own: a small shim around a system API,
a hot loop someone already wrote in C, or a whole library vendored as source. List the sources
in `uni.toml`, declare what Uni calls with `extern fn`, and `uni run`, `uni build` and
`uni test` compile them with the program, for every target it builds for. Nothing has to be
installed beyond the C compiler Uni already uses. SPEC.md section 12.1, "Native code", has the
rules.

## A first one

```
blur/
  uni.toml
  main.uni
  c/
    blur.c
    blur.h
```

```toml
# uni.toml
[package]
name = "blur"

[native]
sources = ["c/blur.c"]
include = ["c"]
```

```c
/* c/blur.c */
#include "blur.h"

void box_blur(unsigned char *pixels, int width, int radius) {
    /* ... */
}
```

```uni
// main.uni
extern fn box_blur(pixels: *u8, width: i32, radius: i32)

fn main() {
    var row = List<u8>.filled(0, 64)
    row[32] = 255
    unsafe {
        box_blur(&row[0], 64, 2)
    }
    print(row[30..35])
}
```

`uni run blur` compiles `c/blur.c` with the program's C compiler, links it, and runs the
program. The second run compiles nothing: the object is kept in the build cache, and so is the
executable.

`extern fn` takes what C passes by value: numbers, `bool`, raw pointers, C function pointers
and structs, declared with `extern struct` when there is no header to read (SPEC.md section
14). Calls need `unsafe`. A list's elements are reached with `&list[0]`, and text with
`text.to_c().ptr`.

## The table

```toml
[native]
sources = ["c/*.c", "c/simd.cc"]       # C, C++ (.cc, .cpp, .cxx), Objective-C (.m, .mm)
include = ["c/include"]                 # -I
defines = ["NDEBUG", "LEVEL=3"]         # -D
flags = ["-Wall"]                       # for every source
cxx_flags = ["-std=c++17"]              # for C++ sources
libraries = ["z", "vendor/libfoo.a"]    # -lz, and a library file

[native.target.linux]
libraries = ["dl"]

[native.target.macos]
frameworks = ["Accelerate"]
```

Paths are relative to the folder of the `uni.toml`, and `*` in a file name matches any text.
`[native.target.linux]`, `macos`, `android` and `ios` add to `[native]` for builds for that
system. A missing source, an unknown key or a framework outside an Apple table is an error that
names the `uni.toml` before anything is compiled.

## How it is compiled

Every source gets the program's flags, so the C matches the Uni code it is linked with:

- a debug build compiles it at `-O0`, a release build at `-O3` with `NDEBUG` defined;
- `--sanitize=address,undefined` puts the sanitizers in the C too, and they report its bugs
  with its file and line;
- `--target aarch64-linux-gnu` compiles it with the cross compiler, and `--static` links it
  into the static executable;
- a release build holds no path of the machine, so it is reproducible from any folder.

C++ is compiled with the C++ compiler of the C compiler: `clang++` for `clang`, `g++` for
`gcc` and for a cross gcc, `zig c++` for `zig cc`; `UNI_CXX` chooses another. C++ code links
the C++ standard library, unless the table says `cxx_runtime = false`, for code that does not
use it. A static build with `musl-gcc` cannot compile C++ (it has no C++ compiler): install
zig.

Objects are kept in the build cache by compiler, flags, path and text, and with each the list of
headers it included, so an edit compiles only the sources it touched, in parallel. A library
file named in `libraries` that changed is linked again, and so is everything when an
environment variable the compiler reads (`CPATH`, `LIBRARY_PATH`, `SDKROOT`,
`MACOSX_DEPLOYMENT_TARGET`, ...) changed.
`UNI_BUILD_LOG=1` says what each build compiled and what it reused:

```
$ UNI_BUILD_LOG=1 uni run .
build: reused native blur.c
build: compiled native simd.cc in 412ms
...
```

`uni clean` removes the objects with the rest of the cache.

## In a dependency

A dependency's `[native]` table comes with it: a program that imports one of the package's
files compiles and links the package's sources. A package that wraps a C library this way
works on every target the C compiles for, and its users install nothing.

A dependency's table can change how its code compiles, but not run anything on the machine that
builds it, since some compiler flags do (`-wrapper` runs a command in place of the compiler,
`-fplugin` loads a library into it). Its `flags` and `cxx_flags` may be:

- `-DNAME`, `-DNAME=VALUE` and `-UNAME`;
- `-Ipath`, with a folder inside the package, relative to its `uni.toml`;
- `-W` warnings, such as `-Wall` and `-Wno-unused-parameter` (not `-Wl,`, `-Wa,` or `-Wp,`);
- `-std=`, `-O0` to `-O3`, `-Os`, `-Oz`, `-Ofast`, `-pthread`;
- `-f` options of code generation and of the language, such as `-fno-exceptions`,
  `-fno-rtti`, `-fPIC`, `-fno-strict-aliasing`, `-fwrapv` and `-fvisibility=hidden`;
- `-m` options for the processor, such as `-mavx2`, `-mno-red-zone` and `-march=armv8.2-a`.

Its `include` folders and library files are inside the package, and its `libraries` and
`frameworks` are names. Any other flag stops the build before anything is compiled:

```
error: ~/.uni/pkg/.../uni.toml: the package `zstd` gives the flag `-fplugin=x.so`, which a dependency may not give: ...
```

Your own package's table is not limited: what it needs beyond the list goes there, or in
`UNI_CFLAGS`.

## The standard library

Modules of the standard library built on C libraries use the same mechanism, from sources
vendored with the compiler in `compiler/third_party`: [`font`](../std/font.md) compiles
HarfBuzz and FreeType the first time a program that imports it is built, about ten seconds on
four cores with clang (see
[decision 0018](../decisions/0018-native-sources.md)), and never again for the same compiler
and flags; [`ui`](../std/ui.md) compiles its default font, Noto Sans held in C arrays, the same
way, and its GPU renderer, `ui.gpu`, a C file against the vendored Vulkan headers, which loads
Vulkan with `dlopen` when it is first used, so nothing needs to be installed to build.

## Not yet

A package's headers are not on the search path of `import c` yet: declare what you call with
`extern fn`, or add `-I` to `UNI_CFLAGS`. Build scripts, `pkg-config` and prebuilt libraries per
target are left for later.
