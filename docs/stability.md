# Stability

This document says what Uni promises not to break, what it may still change, and how
changes are decided and made. It applies from version 1.0. Until then (the 0.x releases) the
same machinery is in use, but a minor release may still break programs; each such break is
written down in [decisions/](decisions/README.md) and, where it can be, comes with a
`uni fix`.

Changes of behaviour made so far before 1.0 that `uni fix` cannot migrate:

- Named fields and arguments are worked out in the order they are written, no longer in the
  order they are declared: the fields of a struct literal, the fields of a variant given by
  name, and arguments passed by name
  ([decision 0010](decisions/0010-named-evaluation-order.md)). Code that writes them
  with side effects out of the declared order now does those effects in the written order,
  and code that moves a value in one written before another that uses it is now an error
  (E0301).

## Versions

The language, the compiler and the standard library are released together under one
version number, the compiler's: `uni --version`. The standard library and the C runtime are
built into the compiler, so there is never a question of which standard library goes with
which compiler. [SPEC.md](../SPEC.md) states the version of the language it describes.

Versions follow [semantic versioning](https://semver.org):

| Release | May contain |
|---|---|
| Patch, `1.2.3` to `1.2.4` | Bug fixes, faster compiling or programs, better messages |
| Minor, `1.2` to `1.3` | All of that, and new language features, new standard library items, new warnings and deprecations |
| Major | Not planned. Changes that would break programs go into a new edition instead (below) |

A package says which compiler it needs with `uni = ">=1.3"` in its `uni.toml`; an older
compiler stops with an error naming both versions instead of failing on what it does not
know (SPEC.md section 12.1).

## What 1.0 guarantees

A program that builds with `uni` 1.x **without warnings** keeps building, and keeps doing
the same, with every later 1.y, as long as its edition stays the same. In particular:

- **Source compatibility.** Code that compiles without warnings keeps compiling. A program
  that has warnings is told what will change: a warning is how a deprecated or
  experimental use is pointed out (W0002, W0003).
- **The standard library.** Every module, type, function, method, field, variant and
  constant of the standard library that is not marked experimental keeps its name, its
  signature and its documented behaviour. New items may be added. A new field of a
  standard library struct has a default, so struct literals keep compiling.
- **Specified behaviour.** What [SPEC.md](../SPEC.md) says a program does: its output, the
  order things happen in where the specification fixes it (section 6), when values are
  freed and `drop` runs (section 10), and which operations are bugs that stop a debug build
  (section 15).
- **The tools' interfaces.** The `uni` commands and flags that are documented, the
  `uni.toml` and `uni.lock` formats, the meaning of every error and warning code (codes
  never change meaning, SPEC.md section 18), and the fields of `uni check --json` (new ones
  may be added).

## What may still change

These may change in any release, and are not breaking changes:

- **Fixes for unsound code.** If the compiler accepts a program that can read freed memory,
  race on data or otherwise break the rules of SPEC.md section 10, a later release may
  reject it, or check it while it runs. Where it can, the release first warns.
- **Diagnostics text.** The wording of messages, labels and fixes, and which fixes are
  offered. The codes stay.
- **Performance.** How fast the compiler and the programs it builds are, and how much
  memory they use, within the C-parity rule (SPEC.md section 1).
- **The generated C.** Its names, layout and runtime are not an interface. Only what a
  program does is.
- **Anything experimental.** Items marked `@experimental` and the experimental modules
  (below), `edition = "next"`, and features this compiler reports as not supported yet
  (E0900).
- **What SPEC.md leaves open.** For example the interleaving of output from tasks that run
  at the same time, and floating-point results inside `@reorder` functions.
- **New warnings.** A minor release may add a warning, so a program that had none may get
  one. A warning never stops a build.

Some changes look harmless but would break programs, and are made only in a new edition:
adding a name to the prelude (a program may declare that name), adding a variant to a
standard library enum (an exhaustive `match` would miss it), adding a keyword, and making
the checker refuse code it accepted for any reason other than soundness.

## Experimental parts of the standard library

Parts of the standard library are new enough that their API may still change. They work
and are tested, but are not covered by the guarantee above. Using one warns (W0003):

- **Whole modules**, warned about at the import: `bench`, `testing`, `dev`, `mongodb`, `template`,
  `signal`, `sync`, `watch`, `ignore`, `diff`, `fuzzy`, `protobuf`, `grpc`, `jsonschema`, `assets`,
  `layout`, `ui` (with `ui.testing`, `ui.gpu`, `ui.editor`, `ui.markdown` and `ui.term`), `unicode`,
  `font`, `text`, `image`, `vector`, `apple`, `accessibility`, `input`, `screen` and `treesitter`.
  `postgres`, `mysql`, `redis` and `bson` became stable before 1.0
  ([decision 0009](decisions/0009-std-api-guidelines.md)).
- **Items marked `@experimental`** in an otherwise stable module, warned about at each use.

A package accepts all of them with

```toml
[features]
experimental = true
```

in its `uni.toml`, and one file accepts one module's with `@experimental import mongodb`.
An experimental item becomes stable when the mark is removed, in a minor release, with a
decision record; until then it may change or go away in any minor release.

## Editions

An edition is a set of changes that would break existing programs, taken up by each
package when it chooses. A package names its edition in `uni.toml`:

```toml
[package]
name = "inventory"
version = "0.1.0"
edition = "2026"
uni = ">=0.1"
```

- Every file of a package is checked in its package's edition, and packages of different
  editions build into one program: a 2026 library can be used from a package of a later
  edition, and the other way around.
- Every compiler supports every edition released before it. An edition the compiler does
  not know is an error that says whether a newer `uni` is needed.
- A `uni.toml` without `edition` means `"2026"`, the first edition, so packages written
  before editions keep their meaning. A file that belongs to no package is checked in the
  newest edition. `uni new` writes the newest edition and the running compiler's version.
- An edition may change syntax, keywords, the prelude, the rules that reject code and the
  meaning of code. It may not change how packages of different editions call each other or
  share values: an item declared in one edition is usable from every other.
- Each change an edition makes comes with a warning in the editions before it and a
  `uni fix` that rewrites the code so it means the same in both. Moving a package to a new
  edition is `uni fix`, then changing the `edition` line.
- `edition = "next"` checks a package with the changes planned for the next edition, so
  they can be tried before it is released. It may still change, and warns (W0004).
- There are editions only when there are changes worth one, and not more often than every
  two years. The editions so far: `2026`.

Inside the compiler, the checker asks for the edition of the code it is looking at
(`Checker::edition_at`), and `modules::load` knows each file's edition before it parses it,
so a change can be made for one edition only.

## Deprecation

Nothing stable is removed without warning. A name, a standard library item or a language
feature is retired in three steps:

1. **Deprecate.** The item is marked where it is declared:

   ```uni
   @deprecated("use `area`", replace: "area")
   pub fn square_area(side: f64): f64 {
       return area(side)
   }
   ```

   Each use in another file warns (W0002) with the message and the place of the
   declaration, and editors strike it through. The replacement exists in the same release.
   A language feature is deprecated with a warning of its own.
2. **Keep it** for at least one minor release, and for a language feature until the next
   edition. A program that uses it still builds and does the same, with a warning.
3. **Migrate with `uni fix`.** With `replace: "name"`, the warning carries a safe fix that
   writes the new name, which `uni fix` and the editors' quick fixes apply. Otherwise the
   message says what to do. Only then is the item removed: from the standard library in a
   later minor release, from the language in the next edition.

`@deprecated` and `@experimental` work the same in any package, so libraries can use them
for their own users (SPEC.md section 14).

## How decisions are made

- **Small changes** (a fix, a new function in the spirit of a module, better messages) are
  made in a pull request, with tests, following [CONTRIBUTING.md](../CONTRIBUTING.md).
- **A change to the language or to stable standard library API** is discussed in an issue
  first. It is made in one pull request that changes [SPEC.md](../SPEC.md), the compiler and
  the tests together, and adds a **decision record** to [decisions/](decisions/README.md):
  what was wrong, what was decided, what was considered instead, and what it costs. Each
  is judged against the design rules of SPEC.md section 1.
- **A larger direction** that is not ready to decide, such as user interfaces, is written up
  in [proposals/](proposals/) and stays out of SPEC.md until it is decided.
- Decision records are never deleted. A decision that is changed later gets a new record
  that says which one it replaces.
