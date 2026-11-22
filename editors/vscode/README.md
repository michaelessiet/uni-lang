# Uni for VS Code

Support for the Uni programming language.

- **Highlighting** from a TextMate grammar, also in `uni` code blocks in Markdown.
- **The language server**, `uni lsp`: errors as you type, formatting, quick fixes, hover, go
  to definition, references, rename, completion, signature help, symbols, inlay hints,
  semantic highlighting and folding.
- **Run, test and debug** the open file.
- **Tests** in the test explorer, one entry for each `test "name" { }` block.
- **Explain Error**: the `uni explain` text of an error code.
- Snippets, tasks and a problem matcher.

## Requirements

The `uni` compiler. The extension runs `uni` from `PATH`; if it is somewhere else, set
`uni.path` to its full path. The language server is the same program, so the editor never
disagrees with the compiler.

Debugging also needs [LLDB DAP](https://marketplace.visualstudio.com/items?itemName=llvm-vs-code-extensions.lldb-dap)
or [CodeLLDB](https://marketplace.visualstudio.com/items?itemName=vadimcn.vscode-lldb).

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
| `Uni: Debug File` | Builds with `uni build -g` and starts the debugger. |
| `Uni: Explain Error` | Shows `uni explain CODE` for the code under the cursor or of the error there; otherwise asks which. Each error also has `Explain E....` among its quick fixes. |
| `Uni: Apply Safe Fixes` | Applies the fixes `uni fix` would: the quick fixes marked as preferred. |
| `Uni: Restart Language Server` | Starts `uni lsp` again. |

## Settings

| Setting | Default | |
|---|---|---|
| `uni.path` | `uni` | The `uni` executable: a name on `PATH` or a full path. |
| `uni.fixOnSave` | `false` | Apply every safe fix when a file is saved. |
| `uni.codeLens` | `true` | Show `Run` and `Debug` above `fn main`. |
| `uni.debug.adapter` | `lldb-dap` | The debugger extension: `lldb-dap` or `lldb` (CodeLLDB). |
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
`uni.debug.adapter`. Breakpoints are set in the `.uni` file. If `uni debugger` has been run,
its LLDB script is loaded, so strings, lists, maps and optionals show as values.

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

For CodeLLDB the type is `lldb`.

## Tasks

"Run Task" offers `uni: build debug`, `uni: build release`, `uni: check` and `uni: test`.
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
