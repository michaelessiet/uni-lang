# 0039: `math` gives the same bits on every system

- Status: accepted
- Date: 2026-12-30
- Changes: docs/std/math.md; `compiler/src/runtime_math.h`, `codegen.rs` and `units.rs`;
  `compiler/third_party/musl`; the pull request that adds this record

## Context

`math.sin` and the like called the C library's functions, and each library rounds the last bit its
own way. Against one reference, over the same arguments, macOS gave another result for 41% of
`tan`'s, 18% of `atan2`'s, 4% of `sin`'s and 0.2% of `pow`'s and `exp`'s, and Linux's glibc for
4%, 18%, 3% and 0.07%. uni prints a float with the digits that tell it from every other, so a
program printed other text on a Mac than on Linux, and a test that compared results passed on one
and failed on the other. The rest of `math` (`sqrt`, `floor`, `min`...) is exact everywhere.

## Decision

These seven functions are compiled into the program from one source: musl's, which is Sun's msun
for the trigonometry and Arm's for `exp`, `log` and `pow`. They use only operations IEEE 754 gives
one answer for, and uni already tells the C compiler not to fuse them (`-ffp-contract=off`). The
results were the same on x86-64 Linux, arm64 Linux and macOS, with and without optimization.

An `f32` is worked out as an `f64` and rounded, so there is one source for both.

## Alternatives

- **Leaving it to the C library** and telling people to compare floats with a tolerance. That is
  sound advice, and doesn't help where the digits go into a file, a hash or a picture.
- **Correctly rounded functions** (CORE-MATH), the one answer everyone could agree on. A larger
  body of code. It could replace this one later without a program having to change, except for bits.
- **An option.** Then a program that passes its tests on one system could still fail on another
  unless its author knew to ask.

## Consequences

Speed, in nanoseconds a call, the C library's and then uni's, optimized:

| | `sin` | `cos` | `tan` | `atan2` | `exp` | `ln` | `pow` |
|---|---|---|---|---|---|---|---|
| x86-64 Linux | 20 / 21 | 18 / 21 | 20 / 23 | 27 / 29 | 5 / 6 | 5 / 6 | 12 / 16 |
| macOS (GitHub's runner) | 13 / 23 | 9 / 18 | 5 / 27 | 38 / 37 | 9 / 3 | 4 / 8 | 17 / 18 |

So trigonometry is about twice as slow on a Mac, and `tan` five times. An `f32` costs what an `f64`
does, where the C library's `f32` functions were up to three times as quick. A program that needs
the system's calls them through `import c "math.h"`.

A program that uses one of these is about 20 KB larger, and results differ in their last bits from
those of earlier versions.
