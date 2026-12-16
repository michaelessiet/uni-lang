# `treesitter`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import treesitter` or the package sets `experimental = true` under
> `[features]` ([docs/stability.md](../stability.md)).

Parsing code into syntax trees with [tree-sitter](https://tree-sitter.github.io) grammars,
editing a tree as its text changes so that the next parse reuses what did not change, and
running queries over trees: the highlights an editor colours code by, and the folds, indents
and text objects grammars ship queries for. tree-sitter's runtime is compiled from
[`compiler/third_party/tree-sitter`](../../compiler/third_party/README.md) into the programs
that import the module, so nothing needs to be installed
([`compiler/std/treesitter.uni`](../../compiler/std/treesitter.uni)).

```uni
@experimental import treesitter

fn main() {
    const json = treesitter.json()
    const text = "\{\"name\": \"uni\", \"ok\": true\}"
    const tree = treesitter.parse(json, text).ok()!
    print(tree.sexp())
    const q = treesitter.query(json, treesitter.JSON_HIGHLIGHTS).ok()!
    for s in q.highlights(tree, text, 0, text.len) {
        print("{q.capture_name(s.capture)} {text[s.start..s.end]}")
    }
}
```

## Grammars

A `Grammar` is a language's parse tables, from the C function its generated `parser.c`
defines. The JSON grammar comes with the module (`treesitter.json()`, and its highlights query
`treesitter.JSON_HIGHLIGHTS`). A program adds any other by listing the grammar's
`src/parser.c`, and its `src/scanner.c` when it has one, in the `[native]` table of its
`uni.toml` (SPEC.md section 12.1), and declaring the function:

```toml
[native]
sources = ["grammars/rust/src/parser.c", "grammars/rust/src/scanner.c"]
include = ["grammars/rust/src"]
```

```uni,ignore
extern fn tree_sitter_rust(): *void

fn rust(): treesitter.Grammar {
    var tables: *void = null
    unsafe {
        tables = tree_sitter_rust()
    }
    return treesitter.grammar("rust", tables)
}
```

The runtime reads grammars generated for versions 13 to 15 of tree-sitter's parse tables
(`MIN_ABI`, `MAX_ABI`); `Parser.parse` gives an error naming the version of any other.

| Function or type | What it is |
|---|---|
| `grammar(name: str, ptr: *void): Grammar` | A grammar from its C function's result; `name` is for messages |
| `json(): Grammar` | The JSON grammar |
| `Grammar.abi(): i64`, `Grammar.kind_name(symbol: i64): String` | Its parse tables' version, and the name of a node kind |

## Trees and edits

`treesitter.parse(grammar, text)` parses with a parser of its own; a `Parser` (from
`Parser.new()`) parses again and again, and `parser.parse(grammar, text, old)` reuses an old
tree's unchanged parts. Before that, the old tree is told of each change with `tree.edit(e)`,
an `Edit` of the bytes `start` to `old_end` that became `start` to `new_end`, with the rows and
columns of those offsets; `edit_of(before, start, end, with)` works one out from the text
before. Copies of a `Tree` share it; `edit` makes the edited copy a tree of its own.

| Method | What it gives |
|---|---|
| `tree.sexp()` | The tree as an S-expression, as tree-sitter's own tests write them |
| `tree.has_error()` | Whether the text had mistakes the parser recovered from (`ERROR` or `MISSING` nodes) |
| `tree.changed_since(old)` | The ranges whose syntax changed since `old`, the edited tree it was parsed from |
| `tree.nodes_around(start, end, named)` | The nodes that hold bytes `start` to `end`, innermost first |
| `tree.fold_ranges(text)` | The ranges of lines that fold in `text`, the text it was parsed from: (first, last) pairs, a named node of three lines or more folding under its first line, its last line kept in view when it holds only closing punctuation or `end` |

Mistakes in the text give a tree with `ERROR` nodes, never an error: an editor highlights what
it can of a half-typed line.

## Queries

`treesitter.query(grammar, source)` compiles a query in tree-sitter's query language; a mistake
is an error naming its kind, line and column. `q.captures(tree, text, start, end)` gives the
captures of the matches in a range, and `q.highlights(tree, text, start, end)` the runs of text
a highlights query colours, each with its capture (`q.capture_name(i)`):

- Where captures overlap, the innermost node's wins. Of captures of one node, the last
  pattern's wins: queries list general patterns first and refine them after
  (`(identifier) @variable`, then `(function_declaration name: (identifier) @function)`), as
  Neovim, Zed and Vitre's highlighter read them.
- Captures whose names start with `_` only serve predicates, and colour nothing.

The text predicates tree-sitter leaves to its host are evaluated here: `#eq?`, `#not-eq?`,
`#any-eq?`, `#any-not-eq?`, `#match?`, `#not-match?`, `#any-match?`, `#any-not-match?` (with
`std regex`), `#lua-match?` and `#not-lua-match?` (Lua's character classes read as regex
ones), `#any-of?` and `#not-any-of?`. Directives (`#set!`, `#select-adjacent!`) and predicates
of other tools are skipped. Injections (code of one language inside another's) are not yet
read: each tree is of one grammar.

## Highlighting an editor

`treesitter.highlighter(grammar, highlights)` makes a `Highlighter` for a `ui.Editor`
(`Editor(buffer, highlighter: Some(Box.new(h)))`, [ui.md](ui.md), "Editors"). It parses the
buffer's text when it first paints it, and after edits parses it again from its last tree,
told of each change the buffer recorded (`editor.Buffer.edits`); after an undo, a redo or a
`reset`, which record none, it parses the text whole. The editor asks it for the lines in view
only, and colours each capture name with the theme's style for it. Copies of a highlighter
share its tree, so a component may keep one in its state and give the editor a copy each time
it builds its view. A highlighter is an `editor.FoldSource` too: given as an editor's `folds`
(`Editor(buffer, folding: true, folds: Some(Box.new(h.copy())))`), the editor folds by the
syntax tree, from the same parse, rather than by indentation, as code editors on tree-sitter
do.

| Method | What it gives |
|---|---|
| `h.highlights(buffer, start, end)` | The `editor.Highlight`s of bytes `start` to `end`, named by capture |
| `h.tree_of(buffer)` | The tree of the buffer's text as it is, parsed again if it changed |
| `h.fold_ranges(buffer)` | The ranges of lines that fold in the buffer's text (`tree.fold_ranges`) |
| `h.parses()` | How many times it parsed the text whole, and again from its last tree |
