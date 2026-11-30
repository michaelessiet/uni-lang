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
    codelens = true,   -- show and refresh the server's code lenses
  },
  run = {
    uni = "uni",                -- the compiler, for the lenses' commands
    dap_adapter = "codelldb",   -- the nvim-dap adapter for Debug and Debug test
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
`vim.lsp.buf.format()`, which formats the selection in visual mode.

## What the server gives

Neovim's own LSP client uses all of it with no more setup: `vim.lsp.buf.definition()`,
`type_definition()`, `implementation()` (from an interface to the types and methods that
implement it, and back), `references()`, `document_highlight()`, `incoming_calls()` and
`outgoing_calls()`, `rename()`, `code_action()` (quick fixes, and `source.fixAll` for every
safe fix), hover, completion, signature help, inlay hints, semantic tokens and symbols.

**Code lenses.** `Run` and `Debug` above `fn main`, `Run test` and `Debug test` above each test.
`setup()` refreshes them as you edit (`lsp.codelens = false` turns that off) and handles their
commands; run the one on the cursor's line with:

```lua
vim.keymap.set("n", "<leader>cl", vim.lsp.codelens.run, { desc = "Run the code lens" })
```

`Run` and `Run test` open a terminal with `uni run FILE` or `uni test FILE --filter NAME`.
`Debug` and `Debug test` build with `uni build -g` (and `--test`), then start
[nvim-dap](https://github.com/mfussenegger/nvim-dap) with the adapter named by
`run.dap_adapter` (`"codelldb"` by default; `"lldb"` or `"gdb"` also work) and the
`uni debugger` scripts loaded, or without nvim-dap, lldb or gdb in a terminal. Breakpoints go
on `.uni` lines: the program's debug information names the `.uni` files.

`test/lsp.lua` checks the plugin against the real server:
`nvim --headless -u NONE -l test/lsp.lua` (Neovim 0.9 or newer).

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
| `lua/uni/init.lua` | `setup()`, and the commands of the code lenses |
| `test/lsp.lua` | Checks the plugin against `uni lsp` in a headless Neovim |
| `queries/uni/highlights.scm` | Generated from `../tree-sitter-uni/queries/highlights.scm` (`npm run sync-queries` there) |
| `queries/uni/{locals,indents,folds,injections,textobjects}.scm` | For nvim-treesitter and nvim-treesitter-textobjects |
