# tree-sitter-uni

A [tree-sitter](https://tree-sitter.github.io/) grammar for the Uni language. It gives editors
syntax highlighting, indentation, folding, text objects and an outline; the other folders in
`editors/` use it.

| Path | What it is |
|---|---|
| `grammar.js` | The grammar. Follows `compiler/src/parser.rs` |
| `src/scanner.c` | External scanner: significant newlines, `<` of type arguments, `(` of closures |
| `src/parser.c`, `src/grammar.json`, `src/node-types.json`, `src/tree_sitter/` | Generated, committed: editors compile these |
| `queries/` | `highlights`, `locals`, `injections`, `tags`, `indents`, `folds`, `textobjects` |
| `test/corpus/` | Parser tests, one section per construct |
| `test/parse-examples.sh` | Parses every `.uni` file of the repository |
| `test/check-queries.sh` | Loads every query file, including the editors' |
| `bindings/rust`, `Cargo.toml` | The `tree-sitter-uni` crate |
| `bindings/node`, `binding.gyp`, `package.json` | The Node package |
| `tree-sitter.json` | Metadata for the `tree-sitter` CLI (file type `uni`, scope `source.uni`) |

## Working on the grammar

```sh
npm install              # installs the tree-sitter CLI into node_modules
npm run generate         # tree-sitter generate --abi 14, rewrites src/
npm test                 # corpus tests, all example files, all query files
```

`npm test` runs three things, which can be run alone:

```sh
npx tree-sitter test             # test/corpus/*.txt
./test/parse-examples.sh         # examples/, compiler/std/, compiler/tests/programs/
./test/check-queries.sh          # every .scm in editors/
```

`parse-examples.sh` fails if any file has an `ERROR` or `MISSING` node. All files parse cleanly
(`examples/errors/` and `examples/draft/` are left out of the check).

The parser is generated with ABI 14, which every current editor loads (Neovim 0.10+, Helix, Zed).
Commit the regenerated `src/` together with `grammar.js`.

To look at a tree or at the highlighting:

```sh
npx tree-sitter parse ../../examples/14_closures.uni
npx tree-sitter highlight ../../examples/14_closures.uni
```

## Queries

`queries/highlights.scm` uses the capture names of Neovim and the tree-sitter CLI. The Neovim,
Helix and Zed folders hold the same patterns under each editor's own names; they are generated:

```sh
npm run sync-queries     # after editing queries/highlights.scm
```

General patterns come first: where several patterns match one node, the last one wins.

## How the grammar handles Uni's syntax

- **Newlines.** The scanner produces a `_newline` token only where the grammar can end a
  statement, so a line end inside `(` `[`, or after an operator, a comma or a dot, is whitespace.
  It produces none when the next line starts with `.`, `??`, `&&`, `||` or `else`.
- **`List<i64>.new()` against `a < b`.** The scanner reads ahead as the compiler's parser does:
  a `<` opens type arguments when the matching `>` is followed by `(`, `.` or `{`.
- **`(x) => x` against `(x)`.** A `(` opens a closure when its matching `)` is followed by `=>`.
- **`if x { }` against `Point { }`.** In the header of `if`, `while`, `for` and `match` there are
  no struct literals and no trailing blocks, as in the compiler. The grammar has a second family
  of expression rules for headers, with the same node names.
- **Keywords as names.** After a dot and before a colon a keyword is an `identifier`
  (`token.type`, `fn any(self)`).

Known differences from the compiler, none of which occur in the repository's code:

- The grammar accepts more than the compiler in places (a keyword as the name of a top-level
  function, a method followed by a comma).
- In a map or set literal, a comma at the start of a line after a newline-separated entry is not
  accepted.
- A closure written directly in an `if`/`while`/`for`/`match` header, outside parentheses, cannot
  have a struct literal as its body.

## Using it

**Rust**

```toml
[dependencies]
tree-sitter = "0.25"
tree-sitter-uni = { path = "editors/tree-sitter-uni" }
```

```rust
let mut parser = tree_sitter::Parser::new();
parser.set_language(&tree_sitter_uni::LANGUAGE.into())?;
let tree = parser.parse(source, None).unwrap();
```

The crate also exports `HIGHLIGHTS_QUERY`, `LOCALS_QUERY`, `INJECTIONS_QUERY`, `TAGS_QUERY`,
`INDENTS_QUERY`, `FOLDS_QUERY`, `TEXTOBJECTS_QUERY` and `NODE_TYPES`. `cargo test` builds the
parser and checks that the queries compile.

**Node**

```js
import Parser from "tree-sitter";
import Uni from "tree-sitter-uni";
const parser = new Parser();
parser.setLanguage(Uni);
```

**Editors.** Zed, Helix and Neovim compile `src/parser.c` and `src/scanner.c` themselves from
this folder of the repository; see `editors/zed`, `editors/helix` and `editors/neovim`.

## License

MIT, as the rest of the repository.
