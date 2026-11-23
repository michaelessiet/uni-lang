-- Uni support for Neovim: the tree-sitter parser and the language server.
--
--   require("uni").setup()
--
-- See README.md for the options.

local M = {}

M.defaults = {
  -- The language server. Set `lsp = false` to leave it alone.
  lsp = {
    cmd = { "uni", "lsp" },
    root_markers = { "uni.toml", ".git" },
  },
  -- The tree-sitter grammar, built by nvim-treesitter (`:TSInstall uni`).
  -- Set `treesitter = false` if you put a prebuilt `parser/uni.so` on the runtimepath.
  treesitter = {
    url = "https://github.com/michaelessiet/uni-lang",
    branch = "main",
    location = "editors/tree-sitter-uni",
    -- A local checkout of editors/tree-sitter-uni, used instead of `url` when set.
    path = nil,
    -- Start tree-sitter highlighting, folding and indentation queries for Uni buffers.
    highlight = true,
  },
}

local function register_parser(opts)
  local ok, parsers = pcall(require, "nvim-treesitter.parsers")
  if not ok then
    return
  end

  local files = { "src/parser.c", "src/scanner.c" }

  if type(parsers.get_parser_configs) == "function" then
    -- nvim-treesitter `master` (the classic API).
    local install_info = {
      url = opts.path or opts.url,
      files = files,
      branch = opts.branch,
      generate_requires_npm = false,
      requires_generate_from_grammar = false,
    }
    if not opts.path then
      install_info.location = opts.location
    end
    parsers.get_parser_configs().uni = {
      install_info = install_info,
      filetype = "uni",
      maintainers = {},
    }
  else
    -- nvim-treesitter `main`: the parser table is rebuilt on every update.
    local function add()
      local install_info
      if opts.path then
        install_info = { path = opts.path, files = files }
      else
        install_info = { url = opts.url, branch = opts.branch, location = opts.location, files = files }
      end
      require("nvim-treesitter.parsers").uni = { install_info = install_info, tier = 2 }
    end
    add()
    vim.api.nvim_create_autocmd("User", {
      pattern = "TSUpdate",
      group = vim.api.nvim_create_augroup("uni_treesitter_parser", { clear = true }),
      callback = add,
    })
  end
end

local function start_treesitter()
  vim.api.nvim_create_autocmd("FileType", {
    pattern = "uni",
    group = vim.api.nvim_create_augroup("uni_treesitter_start", { clear = true }),
    callback = function(args)
      -- Fails quietly when the parser is not installed yet.
      pcall(vim.treesitter.start, args.buf, "uni")
    end,
  })
end

local function start_lsp(opts)
  if vim.lsp.config and vim.lsp.enable then
    -- Neovim 0.11+
    vim.lsp.config("uni", {
      cmd = opts.cmd,
      filetypes = { "uni" },
      root_markers = opts.root_markers,
      settings = opts.settings,
    })
    vim.lsp.enable("uni")
    return
  end

  vim.api.nvim_create_autocmd("FileType", {
    pattern = "uni",
    group = vim.api.nvim_create_augroup("uni_lsp_start", { clear = true }),
    callback = function(args)
      local name = vim.api.nvim_buf_get_name(args.buf)
      local start = name ~= "" and vim.fs.dirname(name) or vim.loop.cwd()
      local found = vim.fs.find(opts.root_markers, { upward = true, path = start })[1]
      vim.lsp.start({
        name = "uni",
        cmd = opts.cmd,
        root_dir = found and vim.fs.dirname(found) or start,
        settings = opts.settings,
      }, { bufnr = args.buf })
    end,
  })
end

function M.setup(opts)
  opts = vim.tbl_deep_extend("force", {}, M.defaults, opts or {})

  if vim.treesitter.language and vim.treesitter.language.register then
    vim.treesitter.language.register("uni", "uni")
  end

  if opts.treesitter then
    register_parser(opts.treesitter)
    if opts.treesitter.highlight then
      start_treesitter()
    end
  end

  if opts.lsp then
    start_lsp(opts.lsp)
  end
end

return M
