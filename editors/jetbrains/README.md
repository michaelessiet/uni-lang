# Uni in JetBrains IDEs

IntelliJ IDEA, CLion, RustRover, PyCharm and the others get Uni in two steps: highlighting
from the TextMate grammar, and everything else from the language server.

Neither step was tried in an IDE while writing this; the bundle is checked only for being
complete and in step with the grammar.

## Highlighting

1. Settings → Editor → TextMate Bundles → `+`.
2. Choose the folder `editors/jetbrains/uni.tmbundle` and apply.

`.uni` files are now highlighted, with `//` comments and bracket pairs set up.

The folder is laid out as a VS Code extension, which the importer reads: a `package.json`
naming the grammar and the language configuration. Both files are copies. After changing
`editors/textmate/uni.tmLanguage.json`, run `npm run sync-grammar` in `editors/vscode`.

## The language server

1. Install the [LSP4IJ](https://plugins.jetbrains.com/plugin/23257-lsp4ij) plugin and restart.
2. Settings → Languages & Frameworks → Language Servers → `+`.
3. On the Server tab: Name `Uni`, Command `uni lsp`. Give the full path if `uni` is not on
   the `PATH` the IDE sees, for example `/usr/local/bin/uni lsp`.
4. On the Mappings tab, under File name patterns, add the pattern `*.uni` with the language
   id `uni`.

Open a `.uni` file. Errors appear as you type, and formatting, quick fixes, hover, go to
definition, references, rename, completion, signature help, inlay hints and folding come from
`uni lsp`. The Language Servers tool window shows the server's state and its messages.
