# Uni for Neovim

A small plugin: file type detection, buffer settings, tree-sitter queries, and a `setup()` that
registers the tree-sitter parser and the language server (`uni lsp`). Neovim 0.10 or newer;
0.11 or newer for `vim.lsp.config`.

## Install

Add this folder to the runtimepath and call `setup()`.

lazy.nvim:

```lua
{
  dir = "/path/to/uni-lang/editors/neovim",
  ft = "uni",
  init = function()
    vim.filetype.add({ extension = { uni = "uni" } })
  end,
  config = function()
    require("uni").setup()
  end,
}
```

Without a plugin manager:

```lua
vim.opt.runtimepath:prepend("/path/to/uni-lang/editors/neovim")
require("uni").setup()
```

## The parser

Either let [nvim-treesitter](https://github.com/nvim-treesitter/nvim-treesitter) build it
(`setup()` registers the grammar with both its `master` and `main` branches):

```vim
:TSInstall uni
```

or build it yourself and put it where Neovim looks for parsers:

```sh
cd /path/to/uni-lang/editors/tree-sitter-uni
mkdir -p ../neovim/parser
cc -O2 -shared -fPIC -Isrc src/parser.c src/scanner.c -o ../neovim/parser/uni.so
```

## Options

The defaults:

```lua
require("uni").setup({
  lsp = {
    cmd = { "uni", "lsp" },
    root_markers = { "uni.toml", ".git" },
  },
  treesitter = {
    url = "https://github.com/michaelessiet/uni-lang",
    branch = "main",
    location = "editors/tree-sitter-uni",
    path = nil,        -- a local checkout of editors/tree-sitter-uni, used instead of `url`
    highlight = true,  -- start tree-sitter highlighting in Uni buffers
  },
})
```

`lsp = false` or `treesitter = false` turns that part off. On Neovim 0.11+ the server is set up
with `vim.lsp.config("uni", ...)` and `vim.lsp.enable("uni")`; on older versions with
`vim.lsp.start` in a `FileType` autocommand. Formatting is the server's:
`vim.lsp.buf.format()`.

Folding and indentation from the queries are opt-in, for example in `after/ftplugin/uni.lua`:

```lua
vim.wo.foldmethod = "expr"
vim.wo.foldexpr = "v:lua.vim.treesitter.foldexpr()"
-- with nvim-treesitter (main branch):
vim.bo.indentexpr = "v:lua.require'nvim-treesitter'.indentexpr()"
```

## Files

| Path | Purpose |
|---|---|
| `ftdetect/uni.lua` | `*.uni` is file type `uni` |
| `ftplugin/uni.lua` | `commentstring` `// %s`, four spaces |
| `lua/uni/init.lua` | `setup()` |
| `queries/uni/highlights.scm` | Generated from `../tree-sitter-uni/queries/highlights.scm` (`npm run sync-queries` there) |
| `queries/uni/{locals,indents,folds,injections,textobjects}.scm` | For nvim-treesitter and nvim-treesitter-textobjects |
