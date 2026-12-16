---
title: AGENTS.md for Uni projects
description: A template AGENTS.md (or CLAUDE.md) that tells AI coding agents how to work in a Uni project.
sidebar:
  order: 6
---

Many agents read an `AGENTS.md` file at the root of a project before they start (Claude Code
reads `CLAUDE.md`; you can point one at the other). This template tells an agent how to work
in a Uni project. Copy it, then add what is particular to yours.

````md
# Working in this project

This project is written in Uni, a language that compiles to C (https://github.com/michaelessiet/uni-lang).
Uni is young: do not assume Rust, Go, Swift or TypeScript rules. Look things up, then check.

## Before writing code

- Read the docs for anything you are unsure of. The site's /llms.txt lists every page, and
  adding .md to a page's address gives its Markdown. Start with /learn/.
- Standard library signatures: /std-api.json, or `uni doc --std --format json -o /tmp/std`.

## After every change

1. `uni check --json` and fix every error. Each has a code; `uni explain CODE` explains it.
   `uni fix .` applies the safe fixes.
2. `uni test` (add `--format json` to read results as JSON).
3. `uni fmt .`

## Language reminders

- `const` and `var`, never `let`; no semicolons.
- A list that grows needs its type: `var xs: List<i64> = []`. `[1, 2]` alone is a fixed array.
- No `+` on strings: use interpolation, `"{a}{b}"`.
- Errors are `Result<T>` with `error("...")` and `?`; missing values are `T?` with `??`.
- A read-only parameter cannot be moved out of: return `.copy()`.

## This project

- Run it: `uni run .`
- Build for release: `uni build main.uni --release`
- (Add your own commands, folders and rules here.)
````

With the [MCP server](/agents/mcp/) or the [skill](/agents/skill/) installed, agents have the
docs and the compiler as tools as well, and need less of this file.
