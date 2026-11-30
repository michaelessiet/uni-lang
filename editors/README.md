# Uni in editors, highlighters and code viewers

Two things give an editor Uni support: a grammar, for colours and structure, and the
language server `uni lsp`, for everything that needs the compiler. `uni lsp --help` says how
to start the server from an editor not listed here.

## What the language server does

Any editor that speaks the Language Server Protocol gets these from `uni lsp` with no
configuration beyond starting it, as far as the editor supports each request:

| | Request |
|---|---|
| Errors and warnings as you type, across every file of the program | `publishDiagnostics` |
| Quick fixes (every fix `uni check` offers), and all safe fixes at once | `codeAction` (`quickfix`, `source.fixAll`) |
| Formatting of a file, or of the lines a selection touches | `formatting`, `rangeFormatting` |
| Hover, go to definition, type definition, implementation | `hover`, `definition`, `typeDefinition`, `implementation` |
| References, highlights, rename | `references`, `documentHighlight`, `rename` |
| Completion and signature help | `completion`, `signatureHelp` |
| Call hierarchy | `prepareCallHierarchy`, `incomingCalls`, `outgoingCalls` |
| Symbols, inlay hints, folding, smart selection | `documentSymbol`, `workspace/symbol`, `inlayHint`, `foldingRange`, `selectionRange` |
| Semantic highlighting | `semanticTokens/full`, `/full/delta`, `/range` |
| Run and Debug above `fn main`, Run test and Debug test above each test | `codeLens` |

The code lenses name commands the editor runs, with the file's URI (and for a test its name)
as arguments:

| Command | Arguments | Does |
|---|---|---|
| `uni.run` | URI | `uni run FILE` |
| `uni.debug` | URI | `uni build -g -o EXE FILE`, then a debugger on `EXE` |
| `uni.runTest` | URI, name | `uni test FILE --filter NAME` |
| `uni.debugTest` | URI, name | `uni build -g --test -o EXE FILE`, then a debugger on `EXE` with `UNI_TEST_FILTER=NAME` |

The VS Code extension and the Neovim plugin handle all four. Helix and Zed show no lenses;
Zed's run buttons do the same from tree-sitter.

The server checks the whole program after each change, waiting 50 ms for typing to pause, and
reuses the files that did not change; on a 50,000-line project an answer after an edit takes
about 0.2 s (`bench/lsp/`). Requests the editor cancels are dropped.

## Debugging

`uni build -g` writes `#line` directives naming each `.uni` file by its full path (and copies
the standard library's files to `~/.uni/debug/std-VERSION/`), so lldb and gdb set breakpoints
and step by Uni line with no source map. `uni debugger` writes the scripts that show text,
lists, maps, sets and optionals as values, and the variables of an async function, which
live in its frame `F` (`frame variable *F` in lldb, `print *F` in gdb).

## The folders

| Folder | For | Gives |
|---|---|---|
| [`vscode/`](vscode/) | VS Code, Cursor, Windsurf, VSCodium | Highlighting, the language server, run and test commands, debugging setup |
| [`zed/`](zed/) | Zed | Highlighting from the tree-sitter grammar, the language server |
| [`neovim/`](neovim/) | Neovim | Tree-sitter highlighting, filetype, `vim.lsp` setup |
| [`helix/`](helix/) | Helix | `languages.toml` and the queries |
| [`jetbrains/`](jetbrains/) | IntelliJ IDEA and the other JetBrains editors | The TextMate grammar, and the server through LSP4IJ |
| [`vim/`](vim/) | Vim, and Neovim without tree-sitter | Syntax, indentation, filetype settings, `:make` with `uni check` |
| [`emacs/`](emacs/) | Emacs | `uni-mode`: highlighting, indentation, compile and format commands, Eglot setup |
| [`sublime/`](sublime/) | Sublime Text, and `bat` | A `.sublime-syntax` file |
| [`kate/`](kate/) | Kate, KWrite, KDevelop, Pandoc | A KSyntaxHighlighting definition |
| [`nano/`](nano/) | GNU nano | A `nanorc` file |
| [`codemirror/`](codemirror/) | CodeMirror 6 and 5 | A language package for web editors |
| [`monaco/`](monaco/) | Monaco | A Monarch grammar and language configuration |
| [`ace/`](ace/) | Ace | An editor mode |
| [`tree-sitter-uni/`](tree-sitter-uni/) | Anything that uses tree-sitter | The grammar, the queries, Rust and Node bindings |
| [`textmate/`](textmate/) | Anything that reads TextMate grammars | `uni.tmLanguage.json` |
| [`shiki/`](shiki/) | Shiki: VitePress, Astro, Docusaurus | The grammar as a Shiki language |
| [`highlightjs/`](highlightjs/) | highlight.js | A language definition |
| [`prism/`](prism/) | Prism | A language definition |
| [`pygments/`](pygments/) | Pygments: Sphinx, MkDocs, Jupyter | A lexer |
| [`rouge/`](rouge/) | Rouge: Jekyll, GitLab | A lexer |
| [`linguist/`](linguist/) | GitHub | What to send to `github-linguist` so GitHub colours `.uni` files |

Each folder has a README with the steps, and its own tests where the tool can run without
the editor. None is published to a marketplace or registry yet; each README says how to
install from this repository.

The grammars are written by hand from `SPEC.md` and checked against every file in
`examples/`. When the language gains syntax, `tree-sitter-uni/grammar.js` and
`textmate/uni.tmLanguage.json` are the two to change first; most of the others follow one
of them.
