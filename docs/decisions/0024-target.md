# 0024: `@target(...)` and file names keep code for some systems only

- Status: accepted
- Date: 2026-12-09
- Changes: SPEC.md section 12.2 (new) and the `os` table of section 13; `uni check --target`
  and `--all-targets` (section 19 through 12.2); the pull request that adds this record

## Context

Decision 0023 made Windows, Linux, macOS, iOS and Android targets of one source. A program
for all of them still needs, in a few places, code for one system: Apple's frameworks, the
Android SDK, Win32. Until now the only way to choose was while the program runs: the `ui`
module asks `apple.available()` and goes to its AppKit host or its headless one. That works
for two systems that both compile everything, and not beyond: code that calls Win32 does not
compile for Android, and a module that is only Apple's cannot be imported on Linux at all.

## Decision

`@target(...)` goes on a top-level declaration or an import and names the systems it is for:
`windows`, `linux`, `macos`, `ios`, `android`, or the groups `apple`, `unix`, `desktop` and
`mobile`. A declaration whose systems do not include the one the program is built for is
dropped right after its file is parsed, before imports are followed: its code is not checked,
and a dropped import's module is not loaded. `@target(else)` keeps a declaration when no other
of its name in the file is kept, which is how a program gives a shim for the systems that lack
something.

```uni
@target(apple) import apple

@target(apple)
fn notify(text: String) { apple.notify(text) }

@target(else)
fn notify(text: String) { print(text) }
```

The system is the one `--target` names, or the machine's. `uni check --target SYSTEM` checks a
program for any of the five, including those Uni cannot build for yet, and `uni check
--all-targets` for all of them, each error said once. A use of a name that was dropped is an
error that names the systems it was declared for and points at the declaration.

A whole file can be for some systems too, by its name, as React Native names its files:
`import notify` takes `notify.macos.uni` on macOS, else the file of a group macOS is in
(`notify.apple.uni`), else `notify.uni`, the fallback for every other system. A module that is
one system's throughout, such as the `ui` module's AppKit host, is a file of its own this way
instead of a file of declarations that each carry the same `@target`. The suffix is not part of
the module's name, so code cannot import one system's file past the choice. No file for the
system, or two group files for it and none of its own, is an error at the import (E0509).

`os.TARGET` is the system's name as a `str`, for small differences inside a function.

## Alternatives

- **Choosing while the program runs** (`apple.available()`, `if os.TARGET == ...`), as now.
  Every branch must compile for every system, so it cannot reach code that only one system
  has. It stays for small differences, through `os.TARGET`.
- **Files named for their system alone**, without `@target`. Keeps each system's code apart,
  but splits what is one function's choice, or one import, over several files. So both are
  taken: the file name for a module that differs throughout, `@target` for a few declarations
  inside a file that is otherwise shared.
- **Go's names and build lines** (`notify_windows.go`, `//go:build`), where every matching file
  of a folder is part of one package. Uni's modules are one file each, so the file that stands
  in for a module is picked by its name, as React Native picks `notify.ios.js` for `./notify`,
  with the plain file as the fallback.
- **`@target` on blocks and statements.** More precise, but a dropped block inside a function
  leaves its locals and control flow to be reasoned about for each system. Declarations are
  enough for the platform layers this is for; blocks can come later.
- **Requiring every name to be declared for every system** (the proposal's first draft). It
  would make each helper of one system's code need an `else` that is never called. Instead a
  name that is missing where it is used is an error there, and `--all-targets` finds it on any
  machine.
- **`os.TARGET` as an enum, its branches decided when compiling.** Typos would be caught, and
  a branch not taken would not be checked, but it needs an enum in a built-in module and
  constant folding in the checker for one comparison. A `str` is enough while `@target`
  carries what cannot be compiled everywhere.

## Consequences

- The standard library can now be written for several systems: the `ui` module's choice of
  host moves from `apple.available()` to `@target` next (docs/proposals/platforms.md, section 11).
- A program's C depends on the system it is for, so `uni build --emit-c` gives that of the
  machine's system unless `--target` names another.
- `@target` on a method inside a struct or interface is not taken (E0006): the struct as a
  whole can have one.
- Dropped code is parsed but not checked, so an error in it is found only when checking for its
  systems; CI should run `uni check --all-targets`.
