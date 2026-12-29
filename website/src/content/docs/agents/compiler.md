---
title: The compiler for agents
description: uni check --json, uni fix, uni explain, uni test --format json and uni doc --format json - the parts of the uni command made for tools and AI agents.
sidebar:
  order: 5
---

The `uni` command prints for people by default and for programs when asked. An agent that
writes Uni should lean on these instead of reading terminal output.

## Errors as JSON: `uni check --json`

`uni check` finds every error without building. With `--json` it prints one JSON object per
line, one for each error or warning:

```sh
uni check --json main.uni
```

```json
{"code":"E0110","severity":"error","message":"unknown name `y`","file":"main.uni","span":{"line":3,"col":11,"end_col":12},"label":"not declared in this scope","source_line":"    print(y)","related":[{"file":"main.uni","line":2,"col":11,"end_col":12,"note":"a similar name is declared here"}],"fixes":[{"description":"change `y` to `x` on line 3","confidence":"suggestion","edits":[{"file":"main.uni","line":3,"col":11,"end_col":12,"replace":"x"}]}]}
```

| Field | Meaning |
|---|---|
| `code` | `E` for errors, `W` for warnings; [every code](/tools/errors/) |
| `span` | Line and columns, from 1 |
| `label` | What is wrong at that spot |
| `related` | Other places that matter, such as the declaration |
| `fixes` | Edits that fix it, each a line, a column range and the text to put there |

`--target linux`, `--target macos` or `--all-targets` check code that differs by system.

## Fixes: `uni fix`

`uni fix PATH` applies every fix the compiler is sure of. Fixes it is less sure of are left
for you (or your agent) to read in the JSON and apply.

## Explanations: `uni explain`

`uni explain E0110` explains a code with a wrong and a right example; `uni explain` with no
code lists every code with a one-line summary. The same text is on this site under
[Errors](/tools/errors/) and in [`/errors.json`](/errors.json).

```
E0110: an unknown name

Nothing with this name is declared where it is used. The suggestion names the
closest declared name.

Wrong:

    fn main() {
        const total = 3
        print(totl)
    }

Right:

    fn main() {
        const total = 3
        print(total)
    }
```

## Tests as JSON: `uni test --format json`

```sh
uni test tests.uni --format json
```

```json
{"type":"test","file":"tests.uni","name":"adds","result":"ok","duration_ms":1.744,"stdout":"","stderr":""}
{"type":"test","file":"tests.uni","name":"fails","result":"failed","duration_ms":2.077,"stdout":"","stderr":"panic: assertion failed: 2 * 2 == 5\n  left:  4\n  right: 5\n  --> tests.uni:6:5\n"}
{"type":"summary","passed":1,"failed":1,"ignored":0,"did_not_build":0,"files":1,"duration_ms":101.441}
```

`result` is `ok`, `failed`, `timeout` or `ignored`. `--format junit` writes JUnit XML for CI.

## APIs as JSON: `uni doc --format json`

`uni doc PATH --format json -o DIR` writes `DIR/docs.json`: every module with its public
items, their signatures and documentation, and the fields and methods of each type.
`uni doc --std --format json` does the same for the standard library; this site serves the
result as [`/std-api.json`](/std-api.json).

## The language server: `uni lsp`

Editors start `uni lsp`, which gives diagnostics, completion, hover with documentation,
go to definition, rename and code actions for the fixes above. An agent working inside an
editor gets them through the editor. See [editors](/guides/editors/).

## Formatting: `uni fmt`

There is one format. `uni fmt PATH` rewrites files in it and `uni fmt --check` only reports,
so an agent's code always looks like everyone else's.
