# Uni for VS Code

Support for the Uni programming language.

- **Highlighting** from a TextMate grammar, also in `uni` code blocks in Markdown.
- **The language server**, `uni lsp`: errors as you type, formatting of a file or a
  selection, quick fixes, hover, go to definition, type definition and implementation,
  references, highlights, rename, completion, signature help, call hierarchy, symbols, inlay
  hints, semantic highlighting, folding and smart selection.
- **Run, test and debug** the open file, and `Run test` and `Debug test` above each test.
- **Tests** in the test explorer, one entry for each `test "name" { }` block, run or debugged.
- **Explain Error**: the `uni explain` text of an error code.
- Snippets, tasks and a problem matcher.

## Requirements

The `uni` compiler. The extension runs `uni` from `PATH`; if it is somewhere else, set
`uni.path` to its full path. The language server is the same program, so the editor never
disagrees with the compiler.

Debugging also needs [CodeLLDB](https://marketplace.visualstudio.com/items?itemName=vadimcn.vscode-lldb),
[LLDB DAP](https://marketplace.visualstudio.com/items?itemName=llvm-vs-code-extensions.lldb-dap)
or the [C/C++ extension](https://marketplace.visualstudio.com/items?itemName=ms-vscode.cpptools)
with gdb.

## Install from this folder

```
cd editors/vscode
npm install
npm run package          # makes uni-lang-0.1.0.vsix
code --install-extension uni-lang-0.1.0.vsix
```

To try it without installing, open this folder in VS Code and press F5 (or run
`code --extensionDevelopmentPath=$PWD`). There is no build step.

## Commands

| Command | What it does |
|---|---|
| `Uni: Run File` | `uni run FILE` in the terminal panel. Also `Run` above `fn main`. |
| `Uni: Test File` | `uni test FILE` in the terminal panel. |
| `Uni: Debug File` | Builds with `uni build -g` and starts the debugger. Also `Debug` above `fn main`. |
| `Run test` above a test | `uni test FILE --filter NAME` in the terminal panel (`uni.runTest`). |
| `Debug test` above a test | Builds the file's tests with `uni build -g --test` and debugs the one test (`uni.debugTest`). |
| `Uni: Explain Error` | Shows `uni explain CODE` for the code under the cursor or of the error there; otherwise asks which. Each error also has `Explain E....` among its quick fixes. |
| `Uni: Apply Safe Fixes` | Applies the fixes `uni fix` would: the quick fixes marked as preferred. |
| `Uni: Restart Language Server` | Starts `uni lsp` again. |

## Settings

| Setting | Default | |
|---|---|---|
| `uni.path` | `uni` | The `uni` executable: a name on `PATH` or a full path. |
| `uni.fixOnSave` | `false` | Apply every safe fix when a file is saved. |
| `uni.codeLens` | `true` | Show `Run` and `Debug` above `fn main`, and `Run test` and `Debug test` above each test. |
| `uni.debug.adapter` | `lldb` | The debugger extension: `lldb` (CodeLLDB), `lldb-dap` or `cppdbg` (the C/C++ extension with gdb). When it is not installed, the first installed of these is used. |
| `uni.trace.server` | `off` | Log the messages to and from the language server. |

Uni files are formatted on save, with four spaces. To turn that off:

```json
"[uni]": { "editor.formatOnSave": false }
```

## Tests

The Testing view lists the `test` blocks of every `.uni` file in the workspace. Running a
file runs `uni test FILE`; running one test runs `uni test FILE --filter NAME`. A failed
`assert` is shown at its line. `--filter` keeps every test whose name contains the text, so
running `parses` also runs `parses twice`; only the test that was asked for is reported.
The Debug profile debugs the test (or every test of a file) as `Debug test` does. The
Coverage profile (VS Code 1.88 or later) runs `uni test --coverage-out FILE` and shows which
lines ran, in the editor and the Test Coverage view; it needs gcc and gcov, as
`uni test --coverage` does.

## Debugging

`Uni: Debug File`, or a launch configuration of type `uni`:

```json
{
    "type": "uni",
    "request": "launch",
    "name": "Uni: debug this file",
    "program": "${file}",
    "args": []
}
```

The extension builds the program with `uni build -g` and hands it to the debugger named by
`uni.debug.adapter`: CodeLLDB, LLDB DAP, or gdb through the C/C++ extension. Breakpoints are
set in the `.uni` file and stepping goes by Uni line. The generated C names each `.uni` file
by its full path, so no source map is needed; the standard library's files are copied to
`~/.uni/debug/std-VERSION/` so that stepping into them shows their source too.

The extension runs `uni debugger` the first time if its scripts are missing, and loads them:
the LLDB script into CodeLLDB and LLDB DAP, the gdb pretty-printers into gdb. Text, lists,
maps, sets and optionals show as values. An async function keeps its variables in its frame:
open `F` in the Variables view to see them.

With `"test": "NAME"`, the configuration debugs the tests of `program` whose name contains
NAME (all of them for `""`) instead of `main`.

To write the debugger's configuration yourself, build first with the `uni: build debug`
task. "Add Configuration" offers both of these:

```json
{
    "type": "lldb-dap",
    "request": "launch",
    "name": "Uni: debug (lldb-dap)",
    "program": "${fileDirname}/${fileBasenameNoExtension}",
    "preLaunchTask": "uni: build debug"
}
```

For CodeLLDB the type is `lldb`, and for gdb `cppdbg` with `"MIMode": "gdb"`.

## Tasks

"Run Task" offers `uni: build debug`, `uni: build release`, `uni: check` and `uni: Run tests`
(`uni test .`, in the Test group, so "Run Test Task" finds it), and `uni: Run tests with
coverage` (`uni test --coverage .`, which prints the coverage of each file).
A task of your own, in `tasks.json`:

```json
{
    "type": "uni",
    "command": "build",
    "args": ["--release", "-o", "bin/app", "src/main.uni"],
    "problemMatcher": "$uni",
    "label": "build app"
}
```

`$uni` reads the errors `uni` prints (`error[E0301]: ...` and ` --> file:line:col`) into the
Problems view.

## Working on the extension

```
npm install
npm test                 # needs the compiler: UNI=/path/to/uni, or compiler/target/release/uni
npm run sync-grammar     # after changing editors/textmate/uni.tmLanguage.json
```

`npm test` runs without VS Code. It checks `package.json`, loads `extension.js` against a
stand-in for the editor's API, talks to the real `uni lsp`, and runs the test explorer's code
on real `uni test` output. The grammar lives in `editors/textmate` and is tested there;
`syntaxes/uni.tmLanguage.json` is a copy.
