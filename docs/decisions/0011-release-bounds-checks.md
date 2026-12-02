# 0011: Release builds check indexes and slices, and `unsafe { x.get_unchecked(i) }` is the opt-out

- Status: accepted
- Date: 2026-12-02
- Changes: SPEC.md sections 14, 15, 16 and 17; the commit that adds this record

## Context

SPEC.md section 15 listed "Index or slice out of bounds" as trapping in a debug build and
unchecked in a release build. So `xs[i]` with a bad `i`, in safe code, read or wrote memory
the program did not own once it was built with `--release`, and only there. That is the build
that meets real input, and design rule 1 does not allow memory safety as the price of speed:
the release build already kept the `shared mut` checks for that reason
([0004](0004-shared-mut-checks-in-release.md)).

Two things had kept the checks out. A check in a loop that C does not have costs instructions,
and the C-parity gate allows 2%. And there was no way to say "I know this index is in bounds"
for the few loops where it would matter.

## Decision

Every build checks `x[i]` and `x[a..b]` on lists, arrays, slices, `str` and `String`, and the
positions given to `insert`, `remove` and `swap`, with the debug build's message and place.

The check is cheap by construction. It is one unsigned comparison (a negative index compares
as a huge one), marked unlikely, and the trap is a separate `noinline`, `cold` function, so a
loop holds a compare and a branch and nothing else. Where clang can prove the index is in range,
as in `for i in 0..a.len { a[i] }`, it drops the check.

Clang does not move a check out of a loop on its own when it cannot prove it, as with
`b[i]` in that loop, or `flags[j]` in a sieve. So a release build helps it: a
`for i in lo..hi` loop that indexes a variable by `i`, where nothing in the loop can change
that variable's length, works out once, before the first pass, whether `lo >= 0` and
`hi <= x.len`. Each of those index checks tests that value first. It does not change in the
loop, so clang makes a copy of the loop without the checks for when it holds (the same loop
unswitching the compiler already relies on for inclusive ranges). When it does not hold, the
checks run and stop the program at exactly the index that is out of bounds, after every pass
before it, so the behaviour is that of a check on every access. A variable qualifies when it
is `const`, or a `var` the loop only indexes and reads the length of, and when nothing in the
function takes its address or lends it to a closure.

The opt-out is `x.get_unchecked(i)` and `x.get_unchecked(a..b)` (or `a..=b`), allowed only in
`unsafe` (E0601 elsewhere, with `x[i]` suggested). It is exactly `x[i]` and `x[a..b]`: the
same place, so it can be read, assigned, changed with `+=` and named with `mut`, and the same
view. A release build leaves its check out. A debug build, `uni test` and `--checked` keep it,
so a test still stops on the mistake; only the shipped build trusts the programmer.

## Alternatives

- **Keep release builds unchecked.** Fast, but safe code could corrupt memory in the build that
  ships, and only there; the reasons of 0004 apply as much to an index as to a view.
- **Turn off index checks inside an `unsafe` block.** No new names, but it changes what `xs[i]`
  means depending on where it stands, and an `unsafe` block written for a pointer would quietly
  drop the checks of every list beside it. `unsafe` enables operations; it does not change
  existing ones.
- **An attribute on a function, such as `@unchecked`.** Coarse: every index in the function
  loses its check, the ones nobody measured included, and nothing at the index says so.
- **Separate methods for reading and writing, as Rust's `get_unchecked` and
  `get_unchecked_mut`.** Uni already has a method that names a place, `map.get_or_insert(k, v)`,
  which is read and assigned through (`+= 1`). One method that is the place is smaller, and
  taking a range as `x[...]` does covers slicing with the same name. The `get_` prefix matches
  that method and is what readers coming from Rust will look for.
- **Trap before the loop when its range is out of bounds.** One check per loop and no copy of
  the loop, but the program would stop before passes that the source says run first, and their
  output would be lost. The loop-invariant test keeps the exact behaviour at the same cost.
- **Use `get_unchecked` in the benchmark kernels.** Not needed: with the loop test, the kernels
  as written, with no `unsafe`, match C (below).

## Consequences

Instructions executed, `python3 bench/run.py --instructions` (valgrind, portable build), before
this change and after it, against C:

| Kernel | Before | After | C | After / C |
|---|---:|---:|---:|---:|
| fib | 67,249,639 | 67,249,602 | 67,245,375 | 1.000 |
| sieve | 66,332,327 | 66,336,700 | 68,822,649 | 0.964 |
| mandel | 36,893,566 | 36,893,568 | 36,929,673 | 0.999 |
| dot | 51,148,467 | 51,149,572 | 51,343,416 | 0.996 |
| trees | 572,487,584 | 572,487,544 | 569,692,303 | 1.005 |

With the checks alone, before the loop test, `sieve` ran 1.289 times C's instructions and
`dot` 2.081 times (`b[i]` in `dot`, `flags[j]` in `sieve`): the gate would have failed. With
it the counts are those of the unchecked build within about four thousand instructions in
66 million: the tests before each loop, and the few hundred by which two runs of one binary
differ. The timed run (`python3 bench/run.py --runs 5`, `-march=native`)
on a shared 4-core virtual machine stayed within its noise: Uni against C went from 0.958 to
0.934 on `sieve` and from 1.019 to 0.927 on `dot`, while the kernels without an index moved as
much (`fib` failed the gate at 1.172 before and `mandel` at 1.164 after, on identical C, and
both passed at 0.902 and 0.916 when run again). The executable grows by the copies of the
loops (the benchmark from 21 KB to 25 KB). The CSV benchmark, whose parsing indexes text as
the standard library does, ran 776,705,146 instructions before and 776,709,957 after (5 MB,
valgrind).

A loop the compiler cannot help, such as one indexing by `order[k]` or by `i + 1`, or a `while`
loop, keeps one compare and branch per access. That is the place for `get_unchecked`, after a
profile shows the check.

The standard library's own indexing is now checked in release builds too. Programs that relied
on reading out of bounds in a release build now stop with a message instead.
