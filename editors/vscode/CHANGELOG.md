# Changelog

## Unreleased

- `Run test` and `Debug test` above each test, and `Run` and `Debug` above `fn main`, from
  the language server's code lenses.
- Debugging a test: a launch configuration with `"test"`, the lens, or the test explorer's
  Debug profile.
- Debugging falls back to gdb through the C/C++ extension when neither CodeLLDB nor LLDB DAP
  is installed. CodeLLDB is now the default. The `uni debugger` scripts are written if
  missing and loaded in each.
- The `uni: Run tests` and `uni: Run tests with coverage` tasks, and a Coverage profile in the
  test explorer that shows the lines `uni test --coverage-out` counts.
- The language server's new features: type definition, implementation, highlights, call
  hierarchy, smart selection, formatting a selection.

## 0.1.0

The first version.

- Highlighting from a TextMate grammar, also inside `uni` code blocks in Markdown.
- The language server `uni lsp`: errors as you type, formatting, quick fixes, hover, go to
  definition, references, rename, completion, signature help, symbols, inlay hints, semantic
  highlighting and folding.
- Commands: Run File, Test File, Debug File, Explain Error, Apply Safe Fixes and Restart
  Language Server.
- Tests in the test explorer, run with `uni test`.
- Debugging through LLDB DAP or CodeLLDB, on programs built with `uni build -g`.
- Tasks of type `uni` and the `$uni` problem matcher.
- Snippets.
