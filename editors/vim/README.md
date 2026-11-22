# Uni for Vim

Classic runtime files, for Vim and for Neovim without tree-sitter (for Neovim with
tree-sitter see `../neovim`).

| File | Does |
|---|---|
| `ftdetect/uni.vim` | `*.uni` is filetype `uni` |
| `syntax/uni.vim` | Highlighting |
| `indent/uni.vim` | Indentation by brackets, four spaces; lines starting with `.`, `??`, `&&`, `||` one level more |
| `ftplugin/uni.vim` | `//` comments, four spaces, `gf` on imports, and `compiler uni` |
| `compiler/uni.vim` | `:make` runs `uni check` on the file and fills the quickfix list |

## Install

With Vim's packages:

```sh
mkdir -p ~/.vim/pack/uni/start
ln -s /path/to/uni-lang/editors/vim ~/.vim/pack/uni/start/uni
```

For Neovim use `~/.config/nvim/pack/uni/start/uni`. With a plugin manager, point it at
this folder. `filetype plugin indent on` and `syntax on` must be set.

For the language server use any LSP plugin with the command `uni lsp`, for example
vim-lsp:

```vim
autocmd User lsp_setup call lsp#register_server({
      \ 'name': 'uni', 'cmd': ['uni', 'lsp'], 'allowlist': ['uni'] })
```

## What it marks

Keywords by kind, built-in types, type names, constants, function names where they are
declared and called, attributes, numbers, characters, comments, strings with escapes.
`{expr}` in a string holds code, with nested braces and a format spec. A keyword after a
dot or before a colon is a name: keywords are `syn match` items, not `syn keyword`, so
that member rules can win over them.

## Test

```sh
sh test/run.sh
```

runs `test/test.vim` in headless Vim: filetype and options, syntax groups on the shared
fixture (`../codemirror/test/fixture.uni`), keyword-led lines of every real `.uni` file,
reindenting 25 real files from nothing, and the `errorformat` on
`examples/errors/const_assign.expected`. Tested with Vim 9.1. Neovim was not installed
here: `VIM_BIN=nvim sh test/run.sh` runs the same tests in it. The vim-lsp snippet is
untested.
