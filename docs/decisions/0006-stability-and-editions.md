# 0006: A stability promise for 1.0, editions, version requirements, `@deprecated` and `@experimental`

- Status: accepted
- Date: 2026-11-30
- Changes: [docs/stability.md](../stability.md); SPEC.md sections 1 (rule 6), 12.1, 14, 18
  and 23

## Context

Uni is heading for 1.0, and had no way to change without breaking programs: no edition to put
a breaking change in, no way to mark an item as going away or as not settled, and no way for a
package to say which compiler it needs. Every change was a break for someone.

## Decision

- **The promise.** A program that builds without warnings keeps building and doing the same
  with every later 1.x compiler, in the same edition: source compatibility, the standard
  library not marked experimental, and the behaviour SPEC.md specifies. Unsound code,
  diagnostics text, performance, the generated C and experimental parts may change.
- **One version** for the language, the compiler and the standard library, under semantic
  versioning, with no major release planned.
- **Editions** (`edition = "2026"` in uni.toml), per package, so packages of different
  editions build together. A missing `edition` means the first; a file outside any package
  gets the newest. `edition = "next"` tries the changes planned for the next one.
- **Version requirements** (`uni = ">=0.1"`), checked before the edition, so an old compiler
  says it is too old.
- **`@deprecated("message", replace: "name")`**: a warning at each use (W0002) with a safe fix
  when there is a replacement. Kept for at least one minor release or edition, then removed.
- **`@experimental`**: a warning at each use (W0003), accepted per package
  (`[features] experimental = true`) or per import (`@experimental import name`). The
  standard library modules bench, dev, postgres, mysql, redis, mongodb, bson and template
  are experimental as a whole: they are days old, or (template) define a small language of
  their own whose syntax is not settled, or (bench, dev) belong to tools that are still
  changing.
- **Decision records** in this folder, and proposals in docs/proposals/.

## Alternatives

- **Attribute syntax `replace = "name"`.** Named arguments in Uni calls are written
  `name: value`, so attributes follow calls.
- **One opt-in for experimental parts** (only the uni.toml feature). A single-file program has
  no uni.toml; `@experimental import` keeps the opt-in next to the use, where a reviewer sees
  it (design rule 4).
- **Marking every item of an experimental module.** Hundreds of attributes and a warning at
  every call; a module that is experimental as a whole warns once, at its import.
- **Deprecated-use warnings in the declaring file too.** An item's own code and tests have to
  keep using it until it is removed; warning there helps no one.
- **Warning when a deprecated variant is matched.** The arm is needed for as long as the
  variant exists, and the replacement fix would make the `match` miss it.

## Consequences

SPEC.md has no draft sections and no open questions. A package without `edition` keeps
compiling. The edition reaches the checker for every file, so the first breaking change can be
made for one edition only.
