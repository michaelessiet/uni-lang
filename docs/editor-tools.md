# Editor tools: a language server, editor extensions and source-level debugging

Step 7 of the plan, before the desktop platform layer. Uni is meant to be easy to read and write
for people and for AI models, and today that ends at the terminal: an editor shows Uni as plain
text, errors appear only after `uni check`, and a debugger shows the generated C. The UI work
(steps 9 and 10) is the largest body of Uni yet, so it should be written with an editor that
understands the language.

This document says what to build, in what order, and how to know it is done. Decisions marked
**Open** are for whoever implements it, recorded in `SPEC.md` section 19 once made.

## Status

Built, with tests in `compiler/tests/lsp.rs` and `compiler/tests/debug.rs`:

- **Error recovery.** The parser carries on at the next statement, member or declaration.
  The lexer leaves out a line it cannot read, and forgets a parenthesis left open before a
  line that starts a declaration. No existing `.expected` file changed.
- **The position index** (`compiler/src/index.rs`), filled while checking when asked for.
- **`uni lsp`** with every feature listed in section 1, and type definition, implementation,
  document highlights, call hierarchy, selection ranges, semantic tokens for a range and as a
  change, range formatting and code lenses (Run and Debug above `main` and each test). Errors
  arrive 43 ms after an edit on the notes service, by checking the whole program again each
  time; on a generated project of 50 modules and 50,000 lines (`bench/lsp/`), about 0.2 s,
  down from 1.1 s, with unchanged files reused and the checker's slow spots fixed.
- **Editors** in [`editors/`](../editors/README.md): VS Code, a tree-sitter grammar, Zed,
  Helix, Neovim, a TextMate grammar, CodeMirror and the common highlighters.
- **Debugging**: `uni build -g`, and `uni debugger` for the lldb and gdb formatters: text,
  lists, maps, sets, optionals and the variables of async functions. `uni build -g --test`
  builds a file's tests for the debugger. The VS Code extension debugs through CodeLLDB, LLDB
  DAP or gdb, and shows the line coverage of `uni test --coverage-out`.

Decisions made:

- **While a file has syntax errors, only those are shown.** The checker still runs on what
  parsed, for hover and completion, but its errors would mostly be about the missing parts.
- **Completion after a dot on a line that does not parse yet** reads what may follow from the
  dot the next line's name was taken for: a half-typed `value.` takes the next line as its
  continuation, and what may follow the dot is the same. Only when that fails is the program
  checked once more with a name put in after the dot.
- **Unchanged files are not parsed again.** Spans are offsets into the program's combined text,
  so a file can be reused only at the same offset: each file open in the editor gets room
  after it, and while a change fits, the files after it keep their offsets. Checking is not
  incremental; the whole program is checked after each change.
- **Range formatting** takes the lines a range touches from the formatted file, which has the
  same tokens on the same lines, and is kept only if formatting the result gives the same
  file as formatting everything.
- **Code lenses name the editor's commands** (`uni.run`, `uni.debug`, `uni.runTest`,
  `uni.debugTest`), not server commands: running a program belongs in the editor's terminal,
  so there is no `workspace/executeCommand`.
- **Signature help reads the text** back to the open parenthesis, then finds the function by
  name, because the call being typed rarely parses.
- **The standard library is written out** to a temporary folder for go to definition, since
  it lives inside the compiler.
- **`uni lsp` and `uni dev` are separate processes** for now.
- **Locals keep a `_` in the debugger** (`total_`): the C name avoids clashing with C's own
  names, and renaming it for debug builds would bring the clashes back.
- **Async frames** show their locals as fields of `F`, and the formatters show only those
  (`frame variable *F`, `print *F`, or `F` opened in an editor). lldb's frame recognizers
  could list them in `frame variable`, but lldb 18 prints recognised values without the
  formatters, so they are not used.

Not done: the error code does not link to its `uni explain` text (the VS Code extension
offers "Explain" as an action instead); checking is not incremental, so a program much
larger than 50,000 lines would be slow; and the examples `26_snip` and `27_lens` this
document mentions were never merged, so the tests use the notes service.

## What exists to build on

- `uni check --json` prints each diagnostic as an object with its code, a span, related places
  and fixes made of exact edits (`examples/errors/*.json`). These map almost directly onto
  the protocol's `Diagnostic`, `DiagnosticRelatedInformation` and `CodeAction`.
- `uni fmt` is canonical and checked to keep every token, so formatting a document is safe.
- `uni fix` knows which fixes are safe; `uni explain CODE` has a page for every error code.
- The front end is fast: about 0.05s to check the notes service, so checking the whole
  program again after every edit is affordable to start with.

What is missing:

- **The parser stops at the first syntax error** and nothing is type-checked after one. A
  file being typed is nearly always invalid somewhere, so without recovery the server would
  go blind while someone types.
- The checker keeps no index from a position to what is there (the name, its type, where it
  was declared), which hover, go to definition and completion all need.
- Debug builds do not emit `#line` directives (a known gap in `compiler/README.md`).

## 1. `uni lsp`

A language server inside the `uni` binary, speaking the Language Server Protocol over
standard input and output. Being the same binary means the server never disagrees with the
compiler. It reads unsaved editor buffers in place of the files on disk.

In this order, each one usable before the next starts:

1. **Diagnostics** as you type, with related information, and the error code linking to its
   `uni explain` text.
2. **Formatting** of a whole document, using `uni fmt`.
3. **Code actions** from each diagnostic's fixes. Safe fixes are marked preferred, so editors
   can apply them on save.
4. **Hover**: the type of a name, how a parameter is passed (`mut`, `own`, view), and the doc
   comment above its declaration.
5. **Go to definition**, including into the standard library and into packages.
6. **Find references**, and **rename**. Rename reuses the machinery of E0003's safe fix,
   which already renames every use.
7. **Completion**: fields and methods after `.`, module members, names in scope, keywords, and
   module paths after `import`. Methods offer their parameters as a snippet.
8. **Signature help**, **document and workspace symbols**, **inlay hints** for inferred types,
   **semantic tokens**, and **folding ranges**.

Requirements:

- **Error recovery in the parser**: resynchronise at the next line or closing brace, keep the
  partial tree, and type-check what parsed. The command-line output should not change for
  files with one error. More than one error may now be reported, so the `.expected` files
  in `examples/errors/` can change.
- **Position index**: while checking, record for each name use its span, its declaration and
  its type. Hover, definition, references, rename and completion all read from it.
- **Speed**: diagnostics within 100 ms of a keystroke on the notes service. Start by checking
  the whole program again after each edit, while keeping the parsed and checked standard library
  cached between edits. Add incremental checking only if that misses the target.
- **Robustness**: a panic in the checker must not take the server down. Catch it, log it, and
  answer with no results.

**Open:** whether the in-memory program is shared with `uni dev` (see
[live-reload.md](live-reload.md)), so that one long-running process both answers the editor
and rebuilds the running program.

## 2. Editor extensions

- **VS Code**, in `editors/vscode`: a TextMate grammar for highlighting before the server
  starts, the language client launching `uni lsp`, the commands `Uni: Run`, `Uni: Test` and
  `Uni: Explain error`, and the test explorer fed by `uni test`.
- **A tree-sitter grammar**, in `editors/tree-sitter-uni`, for Neovim, Helix and Zed. Zed
  also gets an extension that starts `uni lsp`.
- `uni lsp --help` documents how to set up any other editor that speaks the protocol.

## 3. Debugging Uni source

- `uni build -g` emits `#line` directives, so `lldb` and `gdb` step through `.uni` lines,
  and breakpoints set on a `.uni` file work.
- Locals appear under their Uni names. Strings, lists, maps and optionals have debugger
  formatters (an `lldb` Python script and a `gdb` pretty-printer, shipped with the compiler),
  so a `String` shows as text, not a struct.
- The VS Code extension adds a launch configuration through `lldb-dap` (CodeLLDB on
  older setups), so breakpoints are set in the editor.
- **Open:** how async frames are shown, since an `await` turns locals into fields of a
  frame struct.

## Tests

- `compiler/tests/lsp.rs` starts `uni lsp`, sends scripted requests and compares the answers
  with expected JSON. Each feature gets a test that runs against the examples, for example:
  hover over `Store.add` in `24_notes_service`, rename a field across files, and completion
  after `view.` in `27_lens/main.uni`.
- Error recovery gets its own error examples, each a file with several mistakes and the full
  expected list.
- A debugger test builds `20_calculator` with `-g`, sets a breakpoint by Uni line in `lldb`
  in batch mode, and checks the reported location and a local's value.

## Done when

- Writing `examples/26_snip` again from scratch in VS Code would show every error as it is
  typed, never go blind on a half-typed line, and offer hover, definition, rename and
  completion that are right on the examples.
- Every feature above has a test in `cargo test`.
- `uni build -g` programs can be stepped through by Uni line in `lldb` and `gdb`.
