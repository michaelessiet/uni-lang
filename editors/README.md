# Uni in editors, highlighters and code viewers

Two things give an editor Uni support: a grammar, for colours and structure, and the
language server `uni lsp`, for everything that needs the compiler (errors as you type,
hover, go to definition, rename, completion, formatting, fixes). `uni lsp --help` says how
to start the server from an editor not listed here.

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
